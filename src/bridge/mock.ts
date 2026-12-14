import {
  type Backend,
  type Command,
  COMMANDS,
  type EventName,
  type EventPayloads,
  type Unlisten,
} from "./backend";
import { BridgeError } from "./error";
import type { ExcludedProject } from "./generated/ExcludedProject";
import type { ExportOptions } from "./generated/ExportOptions";
import type { FolderReport } from "./generated/FolderReport";
import type { IndexStatus } from "./generated/IndexStatus";
import type { Message } from "./generated/Message";
import type { ProjectSummary } from "./generated/ProjectSummary";
import type { RemovedSession } from "./generated/RemovedSession";
import type { Session } from "./generated/Session";
import type { SessionFilter } from "./generated/SessionFilter";
import type { SessionKind } from "./generated/SessionKind";
import type { SessionRow } from "./generated/SessionRow";
import type { SessionState } from "./generated/SessionState";
import type { Settings } from "./generated/Settings";
import type { Storage } from "./generated/Storage";
import type { SubagentSummary } from "./generated/SubagentSummary";
import type { SessionMarks } from "./generated/SessionMarks";
import type { TagCount } from "./generated/TagCount";
import type { Terminal } from "./generated/Terminal";
import type { TranscriptEntry } from "./generated/TranscriptEntry";
import type { TranscriptView } from "./generated/TranscriptView";
import type { UpdateOffer } from "./generated/UpdateOffer";
import { sameTag, TAG_MAX_CHARS, tagKey, tagName } from "../tags/names";
import { knownSource, sourceName } from "../ui/sources";
import { occurrences, outputOf, searchable } from "./messages";
import { messageText } from "./mock-copy";
import { mockMessageMarkdown, mockSessionMarkdown } from "./mock-export";
import { mockMask } from "./mock-mask";
import {
  mockActivity,
  mockUsageStats,
  summarise,
  type UsageCorpus,
} from "./mock-usage";
import { holdsChips, mockSearch, NO_CHIPS } from "./mock-search";
import { sessionKey } from "./keys";
import data from "./mock-data.json";

/**
 * The fixture corpus as the core indexes it, written by `bun run mock:data`:
 * the core's limits, the stores found, every session, the library's list of
 * them all as the core pages it, the sidebar's projects counted under
 * Everything, each session's transcript by `<source>:<id>`, the version the
 * mock runs as, the space its archive and index take, the core's default
 * settings, and the diagnostics the core reports on it.
 */
export type MockData = {
  /** The most rows a page holds, and characters a page's tool output. */
  limits: { maxPage: number; outputCap: number };
  indexStatus: IndexStatus;
  sessions: Session[];
  library: SessionRow[];
  projects: ProjectSummary[];
  transcripts: Record<string, Message[]>;
  /** The version the mock runs as, the one its diagnostics name. */
  appVersion: string;
  /**
   * The space the archive takes, in bytes by source id, until it is purged,
   * and the index's, in bytes.
   */
  storage: { archive: Record<string, number>; index: number };
  /** Every setting at its default, as on a fresh install. */
  defaultSettings: Settings;
  /**
   * What Copy diagnostics copies, as the core writes it for the corpus, on a
   * machine described the same wherever it is generated, at `appVersion`.
   */
  diagnostics: string;
};

/** The data the mock serves unless a test gives its own. */
export const mockData = data as MockData;

/** Every setting at its default, as on a fresh install. */
export const DEFAULT_SETTINGS: Settings = mockData.defaultSettings;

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

export type MockOptions = {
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
  /** Start from these stored settings instead of the defaults. */
  settings?: Partial<Settings>;
  /** Serve this archive size by source id, in bytes, until it is purged. */
  archive?: Record<string, number>;
  /** The folder the picker returns; null for a cancelled picker. */
  pickedFolder?: string | null;
  /** The folder the save panel saves in; null for a cancelled panel. */
  saveFolder?: string | null;
  /** The terminals installed, instead of Terminal and iTerm2. */
  terminals?: Terminal[];
  /**
   * The newer version the release feed lists, which a check finds; none
   * unless given. With the check on, the check at launch has found it.
   */
  update?: UpdateOffer | null;
  /**
   * Why the hotkey the settings hold could not be registered as the app
   * started; none unless given. Changing the hotkey clears it.
   */
  hotkeyProblem?: string;
};

/** The terminals the mock finds installed unless a test gives its own. */
export const MOCK_TERMINALS: Terminal[] = ["terminal", "iTerm2"];

/** What each terminal is called, as the core names it, in the core's order. */
const TERMINAL_NAMES: Record<Terminal, string> = {
  terminal: "Terminal",
  iTerm2: "iTerm2",
  ghostty: "Ghostty",
  warp: "Warp",
};

/** The folder a session whose folder is not known resumes in, as home. */
const MOCK_HOME = "/Users/you";

/** The folder the mock's picker returns unless a test gives its own. */
export const MOCK_PICKED_FOLDER = "/Users/you/Backups/codex-rollouts";

/** The folder the mock's save panel saves in unless a test gives its own. */
export const MOCK_SAVE_FOLDER = "/Users/you/Documents";

/**
 * What the mock pretends a folder holds, by its name: a "missing" folder is
 * not there; "claude" and "codex" in its name say whose sessions it holds.
 */
function mockFolder(path: string): FolderReport {
  const name = path.toLowerCase();
  return {
    path,
    state: name.includes("missing") ? "missing" : "found",
    sources: name.includes("missing")
      ? []
      : (["claudeCode", "codex"] as const).filter((source) =>
          name.includes(knownSource(source)?.agent.toLowerCase() ?? source),
        ),
  };
}

/** Whether `filter` lists `row`, as the core decides it. */
function lists(filter: SessionFilter, row: SessionRow): boolean {
  if (row.kind === "subagent") return false;
  return filter === "everything" || row.kind === filter;
}

/**
 * Why the session `id` from `source` of `kind`, its file in `state`, cannot be
 * resumed or opened in its desktop app, by the core's rule
 * (src-tauri/src/resume.rs); null when it can. The mock works it out as it
 * serves a row or a header, so a test that changes a row's state sees it.
 */
function resumeBlocked(
  source: string,
  id: string,
  kind: SessionKind,
  state: SessionState,
): string | null {
  const tool = knownSource(source)?.name;
  if (!tool) return `Sessions from ${source} cannot be resumed.`;
  // An id that could read as an option is never handed to a tool.
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(id)) {
    return `Its id is not a plain session id, so ${tool} cannot be asked to resume it safely.`;
  }
  if (state !== "sourcePresent") {
    return `Its source file is gone, so ${tool} cannot resume it: only the archive copy is left.`;
  }
  if (source === "claudeCode" && kind === "subagent") {
    return "A Claude Code subagent cannot be resumed on its own: resume the session that started it.";
  }
  return null;
}

/**
 * `raw` as a tag's name, or the error `command` rejects with when it cannot
 * be one, as the core's `TagName` says it.
 */
function tagOrThrow(command: Command, raw: string): string {
  const name = tagName(raw);
  if (!name) throw new BridgeError(COMMANDS[command], "A tag needs a name.");
  if ([...name].length > TAG_MAX_CHARS) {
    throw new BridgeError(
      COMMANDS[command],
      `A tag can be at most ${TAG_MAX_CHARS} characters long.`,
    );
  }
  return name;
}

/**
 * Whether a transcript shows `message` in `view`: never a turn boundary;
 * without context, only the person's and the agent's messages and the
 * markers between them; as prompts, only what the person typed.
 */
function shows(view: TranscriptView, message: Message): boolean {
  if (view === "prompts") return message.author === "person";
  const kind = message.kind;
  if (
    kind.type === "marker" &&
    (kind.kind === "turnStarted" || kind.kind === "turnCompleted")
  ) {
    return false;
  }
  return (
    view === "withContext" ||
    message.author !== "context" ||
    kind.type === "marker"
  );
}

/** `message` as a transcript page carries it: its tool output capped. */
function entry(message: Message): TranscriptEntry {
  const output = outputOf(message);
  const cap = mockData.limits.outputCap;
  // Fewer UTF-16 units than the cap means fewer characters too.
  if (!output || output.text.length <= cap) {
    return { message, outputChars: null };
  }
  const chars = Array.from(output.text);
  if (chars.length <= cap) return { message, outputChars: null };
  const capped = { ...output, text: chars.slice(0, cap).join("") };
  const kind = message.kind as Extract<
    Message["kind"],
    { type: "toolCall" | "toolResult" }
  >;
  return {
    message: { ...message, kind: { ...kind, output: capped } },
    outputChars: chars.length,
  };
}

/** The rows from `offset` on, at most `limit` and the core's page size. */
function page<T>(rows: readonly T[], offset: number, limit: number): T[] {
  return rows.slice(offset, offset + Math.min(limit, mockData.limits.maxPage));
}

export function createMockBackend(options: MockOptions = {}): MockBackend {
  const failures = new Map<Command, string>();
  const listeners = new Map<EventName, Set<(payload: unknown) => void>>();
  // Sessions only the archive kept leave the library when it is purged.
  let purged = false;
  let archive = options.archive ?? mockData.storage.archive;
  // Sessions the person removed, most recently first.
  let removed: RemovedSession[] = [];
  /** Whether the person removed `session`. */
  const isRemoved = (session: { source: string; id: string }) =>
    removed.some((entry) => sessionKey(entry) === sessionKey(session));
  // Projects the person excluded, by id, with what settings list.
  let excluded: (ExcludedProject & { id: number })[] = [];
  const allProjects = () => options.projects ?? mockData.projects;
  // The person's stars and tags, by session, as the core keeps them in its
  // own data (US-33, US-34): starting from the rows' own.
  const baseRows = options.library ?? mockData.library;
  const stars = new Set(baseRows.filter((row) => row.starred).map(sessionKey));
  const tagged = new Map(
    baseRows
      .filter((row) => row.tags.length > 0)
      .map((row) => [sessionKey(row), row.tags]),
  );
  // Each tag as it was first written, by its name case aside.
  const spellings = new Map<string, string>();
  for (const tags of tagged.values()) {
    for (const tag of tags) {
      if (!spellings.has(tagKey(tag))) spellings.set(tagKey(tag), tag);
    }
  }
  const marksOf = (key: string): SessionMarks => ({
    starred: stars.has(key),
    tags: tagged.get(key) ?? [],
  });
  // The rows as the core serves them: with the person's marks, and why
  // Resume is off for each, by the state the row is in now.
  const library = () =>
    baseRows
      .filter(
        (row) =>
          (!purged || row.state !== "sourceDeleted") &&
          !isRemoved(row) &&
          !excluded.some((project) => project.id === row.projectId),
      )
      .map((row) => ({
        ...row,
        ...marksOf(sessionKey(row)),
        resumeBlocked: resumeBlocked(row.source, row.id, row.kind, row.state),
      }));

  /** The models the session a row lists used. */
  function modelsOf(row: SessionRow): string[] {
    return (
      sessions().find((session) => sessionKey(session) === sessionKey(row))
        ?.models ?? []
    );
  }

  /** Tells the lists the library changed, as the core's commands do. */
  function changed() {
    status = { ...status, revision: status.revision + 1 };
    emit("indexStatus", status);
  }

  /**
   * Tells every view showing marks that a star or a tag changed, as the
   * core's mark commands do, and returns the session's marks.
   */
  function marked(key: string): SessionMarks {
    status = { ...status, marks: status.marks + 1 };
    emit("indexStatus", status);
    return marksOf(key);
  }
  const transcripts = () => options.transcripts ?? mockData.transcripts;
  const sessions = () => options.sessions ?? mockData.sessions;
  // The mock starts past the first run, unless a test or `?firstrun=` asks
  // for it (US-41).
  let settings: Settings = {
    ...DEFAULT_SETTINGS,
    firstRunDone: true,
    ...options.settings,
  };
  let hotkeyProblem = options.hotkeyProblem ?? null;
  let status: IndexStatus = {
    ...(options.indexStatus ?? mockData.indexStatus),
    paused: settings.indexingPaused,
  };
  // The newer version the last check found, and whether it was put off with
  // Later (D-66).
  let updateFound: UpdateOffer | null = settings.updateCheck
    ? (options.update ?? null)
    : null;
  let updateDismissed = false;
  const updateOffered = () => (updateDismissed ? null : updateFound);

  /** The space the archive and the index take, as the core reports it. */
  function storage(): Storage {
    return {
      archive: Object.entries(archive).map(([source, bytes]) => ({
        source,
        bytes,
      })),
      index: mockData.storage.index,
      sourceDeleted: library().filter((row) => row.state === "sourceDeleted")
        .length,
    };
  }

  function emit<E extends EventName>(event: E, payload: EventPayloads[E]) {
    for (const handler of listeners.get(event) ?? []) handler(payload);
  }

  // In a browser (`bun run dev:mock`) the panel opens at `#panel`, a page of
  // its own with its own mock: a hit it opens reaches the main window's page
  // on this channel, as the core sends it to the main window (US-19). The
  // unit tests render one page, so they get none.
  const otherPages =
    import.meta.env.MODE === "mock"
      ? new BroadcastChannel("claudex-history:openHit")
      : null;
  otherPages?.addEventListener(
    "message",
    (event: MessageEvent<EventPayloads["openHit"]>) =>
      emit("openHit", event.data),
  );

  async function respond<T>(command: Command, value: T): Promise<T> {
    const failure = failures.get(command);
    if (failure !== undefined) {
      throw new BridgeError(COMMANDS[command], failure);
    }
    return value;
  }

  /** The transcript of the session `id` from `source`, as `command` asks. */
  function transcriptOf(command: Command, source: string, id: string) {
    const transcript = transcripts()[sessionKey({ source, id })];
    if (!transcript) {
      throw new BridgeError(
        COMMANDS[command],
        "This session is not in the library.",
      );
    }
    return transcript;
  }

  /** The message at `order` in the session `id` from `source`, for `command`. */
  function messageOf(
    command: Command,
    source: string,
    id: string,
    order: number,
  ): Message {
    const message = transcriptOf(command, source, id).find(
      (message) => message.order === order,
    );
    if (!message) {
      throw new BridgeError(
        COMMANDS[command],
        "This message is not in the library.",
      );
    }
    return message;
  }

  /**
   * The subagents the session `id` from `source`, whose messages are
   * `parent`, started, each tied to its spawning call as the core ties it.
   */
  function subagentsOf(
    source: string,
    id: string,
    parent: readonly Message[],
  ): SubagentSummary[] {
    // Codex ties a subagent to its call by the task name the call returned.
    const tasks = new Map<string, string>();
    const orders = new Map<string, number>();
    for (const message of parent) {
      const kind = message.kind;
      if (kind.type !== "toolCall" || kind.name !== "agent") continue;
      orders.set(kind.callId, message.order);
      try {
        const task: unknown = JSON.parse(kind.output?.text ?? "").task_name;
        if (typeof task === "string") tasks.set(task, kind.callId);
      } catch {
        // Not a Codex spawn: Claude Code links by the call's id.
      }
    }
    return sessions()
      .filter(
        (session) =>
          session.source === source &&
          session.kind === "subagent" &&
          session.subagent?.parentId === id,
      )
      .sort(
        (a, b) =>
          (a.started ?? "").localeCompare(b.started ?? "") ||
          a.id.localeCompare(b.id),
      )
      .map((session) => {
        const callId =
          session.subagent?.spawnedBy ??
          tasks.get(session.subagent?.task ?? "") ??
          null;
        return {
          id: session.id,
          callId,
          callOrder: callId === null ? null : (orders.get(callId) ?? null),
          agentType: session.subagent?.agentType ?? null,
          description: session.subagent?.description ?? null,
          messages: (transcripts()[sessionKey(session)] ?? []).filter(
            (message) => message.author !== "context",
          ).length,
        };
      });
  }

  /** The session a subagent's session was started by, if it is one. */
  function parentOf(session: Session): Session | undefined {
    const parent = session.subagent?.parentId;
    return parent === undefined
      ? undefined
      : sessions().find(
          (each) => each.source === session.source && each.id === parent,
        );
  }

  /** What the stats add up: every session still in the app, and more. */
  function usageCorpus(): UsageCorpus {
    const gone = (session: Session): boolean => {
      if (isRemoved(session)) return true;
      const project = projectOf(session);
      if (excluded.some((entry) => entry.id === project)) return true;
      const above = parentOf(session);
      return above ? gone(above) : false;
    };
    return {
      sessions: sessions().filter((session) => !gone(session)),
      messages: (session) => transcripts()[sessionKey(session)] ?? [],
      projectOf,
      projectName: (id) =>
        allProjects().find((project) => project.id === id)?.name ?? null,
    };
  }

  /** The project a session is in: its own row's, or its parent's. */
  function projectOf(session: Session): number | null {
    const key = sessionKey(session);
    const row = baseRows.find((row) => sessionKey(row) === key);
    if (row) return row.projectId;
    const above = parentOf(session);
    return above ? projectOf(above) : null;
  }

  /** The project `id`, unless it is not in the library, for `command`. */
  function projectOrThrow(command: Command, id: number): ProjectSummary {
    const project = allProjects().find((entry) => entry.id === id);
    if (!project || excluded.some((gone) => gone.id === id)) {
      throw new BridgeError(
        COMMANDS[command],
        "This project is not in the library.",
      );
    }
    return project;
  }

  /** The listed session `id` from `source`, which `command` acts on. */
  function rowOf(command: Command, source: string, id: string) {
    const key = sessionKey({ source, id });
    const row = library().find((row) => sessionKey(row) === key);
    if (!row) {
      throw new BridgeError(
        COMMANDS[command],
        "This session is not in the library.",
      );
    }
    return row;
  }

  /** The listed session `id` from `source`, if it can be resumed. */
  function resumable(command: Command, source: string, id: string) {
    const row = rowOf(command, source, id);
    if (row.resumeBlocked) {
      throw new BridgeError(COMMANDS[command], row.resumeBlocked);
    }
    return row;
  }

  /** The session `id` from `source` as Markdown, as `command` asks. */
  function exported(
    command: Command,
    source: string,
    id: string,
    options: ExportOptions,
  ) {
    transcriptOf(command, source, id);
    const row = rowOf(command, source, id);
    const session = sessions().find(
      (session) => sessionKey(session) === sessionKey(row),
    );
    return mockSessionMarkdown(
      {
        id,
        title: row.title,
        sourceName: sourceName(source),
        agent: knownSource(source)?.agent ?? "Agent",
        project: row.project,
        branch: row.branch ?? session?.branch ?? null,
        started: session?.started ?? null,
        lastActive: session?.lastActive ?? row.lastActive,
        models: session?.models ?? [],
        messages: (child) =>
          transcripts()[sessionKey({ source, id: child })] ?? [],
        subagents: (child) =>
          subagentsOf(
            source,
            child,
            transcripts()[sessionKey({ source, id: child })] ?? [],
          ),
      },
      options,
    );
  }

  return {
    appInfo: () =>
      respond("appInfo", {
        version: mockData.appVersion,
        dataDir: "/mock/data",
      }),

    libraryProblem: () =>
      respond("libraryProblem", options.libraryProblem ?? null),

    indexStatus: () => respond("indexStatus", status),

    sessionPage(filter, project, offset, limit, chips = NO_CHIPS) {
      const listed = library().filter(
        (row) =>
          lists(filter, row) &&
          (project === null || row.projectId === project) &&
          holdsChips(row, chips, modelsOf(row)),
      );
      return respond("sessionPage", {
        rows: page(listed, offset, limit),
        total: listed.length,
      });
    },

    projects(filter) {
      const listed = library().filter((row) => lists(filter, row));
      const projects = allProjects()
        .filter((project) => !excluded.some((gone) => gone.id === project.id))
        .map((project) => ({
          ...project,
          sessions: listed.filter((row) => row.projectId === project.id).length,
        }));
      return respond("projects", { all: listed.length, projects });
    },

    async sessionDetail(source, id) {
      const transcript = transcriptOf("sessionDetail", source, id);
      const key = sessionKey({ source, id });
      const row = library().find((row) => sessionKey(row) === key);
      const session = sessions().find((session) => sessionKey(session) === key);
      const records = transcript.flatMap((message) =>
        message.kind.type === "unrecognised" ? [message.kind] : [],
      );
      const state = row?.state ?? "sourcePresent";
      const malformed = records.filter(
        (record) => record.reason === "malformed",
      ).length;
      return respond("sessionDetail", {
        source,
        id,
        title: row?.title ?? null,
        project: row?.project ?? null,
        branch: row?.branch ?? session?.branch ?? null,
        models: session?.models ?? [],
        unrecognised: records.length - malformed,
        malformed,
        state,
        readProblem: null,
        resumeBlocked: resumeBlocked(
          source,
          id,
          row?.kind ?? session?.kind ?? "mine",
          state,
        ),
        ...marksOf(key),
      });
    },

    async usageStats(query) {
      return respond("usageStats", mockUsageStats(query, usageCorpus()));
    },

    async activity(range) {
      return respond("activity", mockActivity(range, usageCorpus()));
    },

    async projectTimeline(filter, id) {
      const project = projectOrThrow("projectTimeline", id);
      const listed = library().filter(
        (row) => lists(filter, row) && row.projectId === id,
      );
      const sources = [...new Set(listed.map((row) => row.source))].sort();
      // Every session of the project costs, whatever the filter (D-57).
      const usage = summarise(
        sessions()
          .filter((session) => projectOf(session) === id)
          .flatMap((session) =>
            session.usage.map((entry) => ({
              source: session.source,
              model: entry.model,
              tokens: entry.tokens,
            })),
          ),
      );
      return respond("projectTimeline", {
        id,
        name: project.name,
        root: project.root,
        remote: project.remote,
        sessions: listed.length,
        sources: sources.map((source) => ({
          source,
          sessions: listed.filter((row) => row.source === source).length,
        })),
        branches: [
          ...new Set(listed.flatMap((row) => (row.branch ? [row.branch] : []))),
        ].sort(),
        usage,
      });
    },

    async setStarred(source, id, starred) {
      const key = sessionKey(rowOf("setStarred", source, id));
      await respond("setStarred", undefined);
      if (starred) stars.add(key);
      else stars.delete(key);
      return marked(key);
    },

    async addTag(source, id, tag) {
      const name = tagOrThrow("addTag", tag);
      const key = sessionKey(rowOf("addTag", source, id));
      await respond("addTag", undefined);
      const held = tagged.get(key) ?? [];
      if (!held.some((each) => sameTag(each, name))) {
        tagged.set(key, [...held, name].sort(caseless));
      }
      if (!spellings.has(tagKey(name))) spellings.set(tagKey(name), name);
      return marked(key);
    },

    async removeTag(source, id, tag) {
      const name = tagOrThrow("removeTag", tag);
      const key = sessionKey(rowOf("removeTag", source, id));
      await respond("removeTag", undefined);
      const held = tagged.get(key) ?? [];
      tagged.set(
        key,
        held.filter((each) => !sameTag(each, name)),
      );
      return marked(key);
    },

    markCounts(filter) {
      const listed = library().filter((row) => lists(filter, row));
      // Each tag once whatever its case, shown as first written.
      const counts = new Map<string, TagCount>();
      for (const row of listed) {
        for (const tag of row.tags) {
          const found = counts.get(tagKey(tag));
          if (found) found.sessions += 1;
          else {
            counts.set(tagKey(tag), {
              name: spellings.get(tagKey(tag)) ?? tag,
              sessions: 1,
            });
          }
        }
      }
      return respond("markCounts", {
        starred: listed.filter((row) => row.starred).length,
        tags: [...counts.values()].sort((a, b) => caseless(a.name, b.name)),
      });
    },

    async transcriptPage(source, id, view, offset, limit) {
      const shown = transcriptOf("transcriptPage", source, id).filter(
        (message) => shows(view, message),
      );
      return respond("transcriptPage", {
        rows: page(shown, offset, limit).map(entry),
        total: shown.length,
      });
    },

    async unrecognisedRecords(source, id) {
      return respond(
        "unrecognisedRecords",
        transcriptOf("unrecognisedRecords", source, id).filter(
          (message) => message.kind.type === "unrecognised",
        ),
      );
    },

    async transcriptFind(source, id, view, query) {
      const needle = query.toLowerCase();
      const shown = transcriptOf("transcriptFind", source, id).filter(
        (message) => shows(view, message),
      );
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

    async transcriptPosition(source, id, view, order) {
      const shown = transcriptOf("transcriptPosition", source, id).filter(
        (message) => shows(view, message),
      );
      return respond(
        "transcriptPosition",
        shown.filter((message) => message.order < order).length,
      );
    },

    async subagents(source, id) {
      const parent = transcriptOf("subagents", source, id);
      return respond("subagents", subagentsOf(source, id, parent));
    },

    async transcriptMessage(source, id, order) {
      const message = messageOf("transcriptMessage", source, id, order);
      return respond("transcriptMessage", message);
    },

    async messageMarkdown(source, id, order) {
      const message = messageOf("messageMarkdown", source, id, order);
      return respond("messageMarkdown", mockMessageMarkdown(message));
    },

    async panelCopy(source, id, order, part) {
      const message = messageOf("panelCopy", source, id, order);
      // What leaves the app has its likely secrets masked (NFR-13).
      return respond("panelCopy", mockMask(messageText(message, part)));
    },

    terminals: () => {
      const installed = options.terminals ?? MOCK_TERMINALS;
      return respond(
        "terminals",
        (Object.keys(TERMINAL_NAMES) as Terminal[]).map((terminal) => ({
          terminal,
          name: TERMINAL_NAMES[terminal],
          // macOS always has Terminal.
          installed: terminal === "terminal" || installed.includes(terminal),
        })),
      );
    },

    async resumeSession(source, id) {
      resumable("resumeSession", source, id);
      return respond("resumeSession", undefined);
    },

    async openInDesktop(source, id) {
      resumable("openInDesktop", source, id);
      // Each session opens in its agent's app: Claude's or Codex's.
      const app = knownSource(source)?.agent ?? source;
      return respond(
        "openInDesktop",
        `Asked the ${app} desktop app to open it.`,
      );
    },

    async resumeCommand(source, id) {
      const row = resumable("resumeCommand", source, id);
      const folder = shellWord(row.folder ?? MOCK_HOME);
      const command =
        source === "codex"
          ? `codex resume -C ${folder} -- ${shellWord(id)}`
          : `claude --resume ${shellWord(id)}`;
      return respond("resumeCommand", `cd ${folder} && ${command}`);
    },

    async sessionMarkdown(source, id, include) {
      const { markdown } = exported("sessionMarkdown", source, id, include);
      return respond("sessionMarkdown", markdown);
    },

    async saveSessionMarkdown(source, id, include) {
      const { fileName } = exported("saveSessionMarkdown", source, id, include);
      const folder =
        options.saveFolder === undefined
          ? MOCK_SAVE_FOLDER
          : options.saveFolder;
      return respond(
        "saveSessionMarkdown",
        folder === null ? null : `${folder}/${fileName}`,
      );
    },

    async rebuildIndex() {
      await respond("rebuildIndex", undefined);
      // Every session is read again: a run from none to all of them.
      const total = library().length;
      const progress = { job: "index", done: 0, total };
      status = { ...status, running: true, progress };
      emit("indexStatus", status);
      setTimeout(() => {
        status = {
          ...status,
          running: false,
          progress: { ...progress, done: total },
        };
        emit("indexStatus", status);
      }, 600);
    },

    storage: () => respond("storage", storage()),

    diagnostics: () => respond("diagnostics", mockData.diagnostics),

    async purgeArchive() {
      await respond("purgeArchive", undefined);
      purged = true;
      archive = {};
      settings = { ...settings, archiveEnabled: false };
      emit("settings", settings);
      return storage();
    },

    vendorRetention: () =>
      respond("vendorRetention", {
        days: 30,
        set: false,
        settingsFile: "/Users/you/.claude/settings.json",
        setting: "cleanupPeriodDays",
      }),

    pickFolder: () =>
      respond(
        "pickFolder",
        options.pickedFolder === undefined
          ? MOCK_PICKED_FOLDER
          : options.pickedFolder,
      ),

    extraFolders: () =>
      respond("extraFolders", settings.extraFolders.map(mockFolder)),

    async addFolder(path) {
      if (settings.extraFolders.includes(path)) {
        throw new BridgeError(
          COMMANDS.addFolder,
          `${path} is already in the list.`,
        );
      }
      const added = mockFolder(path);
      settings = {
        ...settings,
        extraFolders: [...settings.extraFolders, path],
      };
      emit("settings", settings);
      // The run that follows reports the stores the folder holds.
      status = {
        ...status,
        stores: [
          ...status.stores,
          ...added.sources.map((source) => ({
            source,
            name: sourceName(source),
            path,
            origin: "extraFolder" as const,
            state: "found" as const,
            sessions: 3,
            problem: null,
          })),
        ],
      };
      emit("indexStatus", status);
      return respond("addFolder", settings.extraFolders.map(mockFolder));
    },

    async removeFolder(path) {
      settings = {
        ...settings,
        extraFolders: settings.extraFolders.filter((folder) => folder !== path),
      };
      emit("settings", settings);
      status = {
        ...status,
        stores: status.stores.filter(
          (store) => store.origin !== "extraFolder" || store.path !== path,
        ),
      };
      emit("indexStatus", status);
      return respond("removeFolder", settings.extraFolders.map(mockFolder));
    },

    async removeSession(source, id) {
      const row = rowOf("removeSession", source, id);
      await respond("removeSession", undefined);
      removed = [
        {
          source,
          id,
          title: row.title,
          lastActive: row.lastActive,
          removedAt: new Date().toISOString(),
          restorable: row.state !== "sourceDeleted",
        },
        ...removed,
      ];
      changed();
    },

    removedSessions: () => respond("removedSessions", removed),

    async restoreSession(source, id) {
      if (!isRemoved({ source, id })) {
        throw new BridgeError(
          COMMANDS.restoreSession,
          "This session is not among those removed.",
        );
      }
      await respond("restoreSession", undefined);
      const key = sessionKey({ source, id });
      removed = removed.filter((entry) => sessionKey(entry) !== key);
      changed();
    },

    projectSessionCount: (project) =>
      respond(
        "projectSessionCount",
        baseRows.filter((row) => row.projectId === project).length,
      ),

    async excludeProject(project) {
      const found = projectOrThrow("excludeProject", project);
      await respond("excludeProject", undefined);
      excluded = [
        {
          id: project,
          root: found.root,
          name: found.name,
          excludedAt: new Date().toISOString(),
        },
        ...excluded,
      ];
      changed();
    },

    excludedProjects: () =>
      respond(
        "excludedProjects",
        excluded.map(({ root, name, excludedAt }) => ({
          root,
          name,
          excludedAt,
        })),
      ),

    async includeProject(root) {
      if (!excluded.some((entry) => entry.root === root)) {
        throw new BridgeError(
          COMMANDS.includeProject,
          "This project is not among those excluded.",
        );
      }
      await respond("includeProject", undefined);
      excluded = excluded.filter((entry) => entry.root !== root);
      changed();
    },

    search: (query) =>
      respond(
        "search",
        mockSearch(query, {
          sessions: sessions(),
          library: library(),
          transcripts: transcripts(),
          lists: (row) =>
            lists(query.filter, row) &&
            holdsChips(row, query.chips, modelsOf(row)),
        }),
      ),

    panelShown: () => respond("panelShown", undefined),
    hidePanel: () => respond("hidePanel", undefined),
    async openHit(hit) {
      await respond("openHit", undefined);
      // The main window hears it at once on this page, and on its own.
      emit("openHit", hit);
      otherPages?.postMessage(hit);
    },

    async chipValues(kind, prefix) {
      const values =
        kind === "project"
          ? allProjects().map((project) => project.name)
          : kind === "branch"
            ? library().flatMap((row) => (row.branch ? [row.branch] : []))
            : kind === "tag"
              ? [...tagged.values()].flat()
              : sessions().flatMap((session) => session.models);
      const wanted = prefix.toLowerCase();
      return respond(
        "chipValues",
        [...new Set(values)]
          .filter((value) => value.toLowerCase().startsWith(wanted))
          .sort()
          .slice(0, 8),
      );
    },

    settings: () => respond("settings", settings),

    async updateSettings(changes) {
      // As the core, a hotkey must hold Command, Control or Option.
      const hotkey = changes.quickSearchHotkey;
      if (
        typeof hotkey === "string" &&
        !/(^|\+)(Control|Ctrl|Alt|Option|Super|Cmd|Command|CommandOrControl)\+/i.test(
          hotkey,
        )
      ) {
        return Promise.reject(
          new BridgeError(
            COMMANDS.updateSettings,
            "That shortcut needs Command, Control or Option, so it does not take a key from typing.",
          ),
        );
      }
      const updated = await respond("updateSettings", {
        ...settings,
        ...changes,
      });
      settings = updated;
      if ("quickSearchHotkey" in changes) hotkeyProblem = null;
      emit("settings", updated);
      if (status.paused !== updated.indexingPaused) {
        status = { ...status, paused: updated.indexingPaused };
        emit("indexStatus", status);
      }
      return updated;
    },

    hotkeyProblem: () => respond("hotkeyProblem", hotkeyProblem),

    updateOffer: () => respond("updateOffer", updateOffered()),

    async checkForUpdate() {
      // As the core, a check offers what it finds again, even after Later.
      updateFound = await respond("checkForUpdate", options.update ?? null);
      updateDismissed = false;
      emit("updateOffer", updateOffered());
      return updateFound;
    },

    async dismissUpdate() {
      await respond("dismissUpdate", undefined);
      updateDismissed = true;
      emit("updateOffer", null);
    },

    async installUpdate() {
      if (!updateFound) {
        throw new BridgeError(
          COMMANDS.installUpdate,
          "There is no update to install. Check for updates again.",
        );
      }
      await respond("installUpdate", undefined);
      // A browser has no app to replace or relaunch: it only downloads.
      emit("progress", { job: "update", done: 1, total: 1 });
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

    emit,

    fail(command, message) {
      failures.set(command, message);
    },
  };
}

/** `word` as one word for a POSIX shell, quoted only when it needs it. */
function shellWord(word: string): string {
  return /^[A-Za-z0-9_./:@%+=,-]+$/.test(word)
    ? word
    : `'${word.replaceAll("'", "'\\''")}'`;
}

/** Orders names alphabetically, case aside. */
function caseless(a: string, b: string): number {
  return a.localeCompare(b, "en", { sensitivity: "base" });
}
