import {
  type Backend,
  type Command,
  COMMANDS,
  type EventName,
  type EventPayloads,
  type Unlisten,
} from "./backend";
import { BridgeError } from "./error";
import type { IndexStatus } from "./generated/IndexStatus";
import type { Message } from "./generated/Message";
import type { Session } from "./generated/Session";
import data from "./mock-data.json";

/**
 * The fixture corpus as the core indexes it, written by `bun run mock:data`:
 * the stores found, every session, and each session's transcript by
 * `<source>:<id>`.
 */
export type MockData = {
  indexStatus: IndexStatus;
  sessions: Session[];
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
};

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
