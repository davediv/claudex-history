import {
  type Backend,
  type Command,
  COMMANDS,
  type EventName,
  type EventPayloads,
  MAX_PAGE,
  type Unlisten,
} from "./backend";
import { BridgeError } from "./error";
import type { IndexStatus } from "./generated/IndexStatus";
import type { Message } from "./generated/Message";
import type { ProjectSummary } from "./generated/ProjectSummary";
import type { Session } from "./generated/Session";
import type { SessionFilter } from "./generated/SessionFilter";
import type { SessionRow } from "./generated/SessionRow";
import type { TranscriptEntry } from "./generated/TranscriptEntry";
import { occurrences, searchable } from "../transcript/find";
import data from "./mock-data.json";

/**
 * The fixture corpus as the core indexes it, written by `bun run mock:data`:
 * the stores found, every session, the library's list of them all as the
 * core pages it, the sidebar's projects counted under Everything, and each
 * session's transcript by `<source>:<id>`.
 */
export type MockData = {
  indexStatus: IndexStatus;
  sessions: Session[];
  library: SessionRow[];
  projects: ProjectSummary[];
  transcripts: Record<string, Message[]>;
};

/** The data the mock serves unless a test gives its own. */
export const mockData = data as MockData;

/**
 * A backend that serves the bridge contract from memory, so the interface
 * runs in a plain browser (`bun run dev:mock`) and in tests. Tests drive it
 * with `emit` and `fail`.
 */
export interface MockBackend extends Backend {
  /** Sends `payload` to every listener for `event`. */
  emit<E extends EventName>(event: E, payload: EventPayloads[E]): void;
  /** Makes every later call of `command` reject with `message`. */
  fail(command: Command, message: string): void;
}

type MockOptions = {
  /** Serve the library as unavailable, for this reason. */
  libraryProblem?: string;
  /** Serve this index status instead of the finished fixture run. */
  indexStatus?: IndexStatus;
  /**
   * Serve this list, newest first, instead of the fixture corpus's. It is
   * read on every call, so a test can add rows as indexing would.
   */
  library?: SessionRow[];
  /** Serve these projects, most recently active first, with `library`. */
  projects?: ProjectSummary[];
  /** Serve these transcripts, by `<source>:<id>`, instead of the corpus's. */
  transcripts?: Record<string, Message[]>;
  /** Serve these sessions, which name the subagents, instead of the corpus's. */
  sessions?: Session[];
};

/** Whether `filter` lists `row`, as the core decides it. */
function lists(filter: SessionFilter, row: SessionRow): boolean {
  if (row.kind === "subagent") return false;
  return filter === "everything" || row.kind === filter;
}

/**
 * Whether a transcript shows `message`, with `context` or without: without,
 * only the person's and the agent's messages and the markers between them.
 */
function shows(context: boolean, message: Message): boolean {
  return (
    context || message.author !== "context" || message.kind.type === "marker"
  );
}

/** The most characters of a tool's output a transcript page carries. */
export const OUTPUT_CAP = 16 * 1024;

/** `message` as a transcript page carries it: its tool output capped. */
function entry(message: Message): TranscriptEntry {
  const kind = message.kind;
  if (kind.type !== "toolCall" && kind.type !== "toolResult") {
    return { message, outputChars: null };
  }
  const output = kind.output;
  // Fewer UTF-16 units than the cap means fewer characters too.
  if (!output || output.text.length <= OUTPUT_CAP) {
    return { message, outputChars: null };
  }
  const chars = Array.from(output.text);
  if (chars.length <= OUTPUT_CAP) return { message, outputChars: null };
  const capped = { ...output, text: chars.slice(0, OUTPUT_CAP).join("") };
  return {
    message: { ...message, kind: { ...kind, output: capped } },
    outputChars: chars.length,
  };
}

/** The core's error for a session the library does not hold. */
function notIndexed(command: Command): BridgeError {
  return new BridgeError(
    COMMANDS[command],
    "This session is not in the library.",
  );
}

export function createMockBackend(options: MockOptions = {}): MockBackend {
  const failures = new Map<Command, string>();
  const listeners = new Map<EventName, Set<(payload: unknown) => void>>();

  async function respond<T>(command: Command, value: T): Promise<T> {
    const failure = failures.get(command);
    if (failure !== undefined) {
      throw new BridgeError(COMMANDS[command], failure);
    }
    return value;
  }

  return {
    appInfo: () =>
      respond("appInfo", { version: "0.1.0-mock", dataDir: "/mock/data" }),

    libraryProblem: () =>
      respond("libraryProblem", options.libraryProblem ?? null),

    indexStatus: () =>
      respond("indexStatus", options.indexStatus ?? mockData.indexStatus),

    sessionPage(filter, project, offset, limit) {
      const listed = (options.library ?? mockData.library).filter(
        (row) =>
          lists(filter, row) && (project === null || row.projectId === project),
      );
      const rows = listed.slice(offset, offset + Math.min(limit, MAX_PAGE));
      return respond("sessionPage", { offset, rows, total: listed.length });
    },

    projects(filter) {
      const listed = (options.library ?? mockData.library).filter((row) =>
        lists(filter, row),
      );
      const projects = (options.projects ?? mockData.projects).map(
        (project) => ({
          ...project,
          sessions: listed.filter((row) => row.projectId === project.id).length,
        }),
      );
      return respond("projects", { all: listed.length, projects });
    },

    async sessionDetail(source, id) {
      const records = (options.transcripts ?? mockData.transcripts)[
        `${source}:${id}`
      ]?.filter((message) => message.kind.type === "unrecognised");
      const malformed =
        records?.filter(
          (message) =>
            message.kind.type === "unrecognised" &&
            message.kind.reason === "malformed",
        ).length ?? 0;
      const row = (options.library ?? mockData.library).find(
        (row) => row.source === source && row.id === id,
      );
      const session = mockData.sessions.find(
        (session) => session.source === source && session.id === id,
      );
      if (!row && !session) throw notIndexed("sessionDetail");
      return respond("sessionDetail", {
        source,
        id,
        kind: row?.kind ?? session?.kind ?? "mine",
        title: row?.title ?? null,
        folder: row?.folder ?? session?.folder ?? null,
        project: row?.project ?? null,
        branch: row?.branch ?? session?.branch ?? null,
        models: session?.models ?? [],
        started: session?.started ?? null,
        lastActive: row?.lastActive ?? session?.lastActive ?? null,
        unrecognised: (records?.length ?? 0) - malformed,
        malformed,
      });
    },

    async transcriptPage(source, id, context, offset, limit) {
      const transcript = (options.transcripts ?? mockData.transcripts)[
        `${source}:${id}`
      ];
      if (!transcript) throw notIndexed("transcriptPage");
      const shown = transcript.filter((message) => shows(context, message));
      const entries = shown
        .slice(offset, offset + Math.min(limit, MAX_PAGE))
        .map(entry);
      return respond("transcriptPage", {
        offset,
        entries,
        total: shown.length,
      });
    },

    async unrecognisedRecords(source, id) {
      const transcript = (options.transcripts ?? mockData.transcripts)[
        `${source}:${id}`
      ];
      if (!transcript) throw notIndexed("unrecognisedRecords");
      return respond(
        "unrecognisedRecords",
        transcript.filter((message) => message.kind.type === "unrecognised"),
      );
    },

    async transcriptFind(source, id, context, query) {
      const transcript = (options.transcripts ?? mockData.transcripts)[
        `${source}:${id}`
      ];
      if (!transcript) throw notIndexed("transcriptFind");
      const needle = query.toLowerCase();
      const shown = transcript.filter((message) => shows(context, message));
      return respond(
        "transcriptFind",
        shown.flatMap((message, index) =>
          searchable(message).flatMap(({ part, texts }) => {
            const count = texts.reduce(
              (sum, text) => sum + occurrences(text, needle),
              0,
            );
            return count > 0
              ? [{ index, order: message.order, part, count }]
              : [];
          }),
        ),
      );
    },

    async subagents(source, id) {
      const transcripts = options.transcripts ?? mockData.transcripts;
      const parent = transcripts[`${source}:${id}`];
      if (!parent) throw notIndexed("subagents");
      // Codex ties a subagent to its call by the task name the call returned.
      const tasks = new Map<string, string>();
      for (const message of parent) {
        const kind = message.kind;
        if (kind.type !== "toolCall" || kind.name !== "agent") continue;
        try {
          const task: unknown = JSON.parse(kind.output?.text ?? "").task_name;
          if (typeof task === "string") tasks.set(task, kind.callId);
        } catch {
          // Not a Codex spawn: Claude Code links by the call's id.
        }
      }
      return respond(
        "subagents",
        (options.sessions ?? mockData.sessions)
          .filter(
            (session) =>
              session.source === source &&
              session.kind === "subagent" &&
              session.subagent?.parentId === id,
          )
          .sort((a, b) => (a.started ?? "").localeCompare(b.started ?? ""))
          .map((session) => ({
            id: session.id,
            callId:
              session.subagent?.spawnedBy ??
              tasks.get(session.subagent?.task ?? "") ??
              null,
            agentType: session.subagent?.agentType ?? null,
            description: session.subagent?.description ?? null,
            messages: (transcripts[`${source}:${session.id}`] ?? []).filter(
              (message) => message.author !== "context",
            ).length,
          })),
      );
    },

    async transcriptMessage(source, id, order) {
      const message = (options.transcripts ?? mockData.transcripts)[
        `${source}:${id}`
      ]?.find((message) => message.order === order);
      if (!message) {
        throw new BridgeError(
          COMMANDS.transcriptMessage,
          "This message is not in the library.",
        );
      }
      return respond("transcriptMessage", message);
    },

    openUrl: (url) =>
      respond(
        "openUrl",
        void window.open(url, "_blank", "noopener,noreferrer"),
      ),

    async listen(event, handler): Promise<Unlisten> {
      const handlers = listeners.get(event) ?? new Set();
      listeners.set(event, handlers);
      const listener = handler as (payload: unknown) => void;
      handlers.add(listener);
      return () => void handlers.delete(listener);
    },

    emit(event, payload) {
      for (const handler of listeners.get(event) ?? []) handler(payload);
    },

    fail(command, message) {
      failures.set(command, message);
    },
  };
}
