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
};

/** Whether `filter` lists `row`, as the core decides it. */
function lists(filter: SessionFilter, row: SessionRow): boolean {
  if (row.kind === "subagent") return false;
  return filter === "everything" || row.kind === filter;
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
