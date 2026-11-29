import type { Backend, EventPayloads, Unlisten } from "./backend";
import { BridgeError } from "./error";
import type { EventName } from "./generated/EventName";

type Command = Exclude<keyof Backend, "listen">;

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

export function createMockBackend(): MockBackend {
  const failures = new Map<Command, string>();
  const listeners = new Map<EventName, Set<(payload: unknown) => void>>();

  async function respond<T>(command: Command, value: T): Promise<T> {
    const failure = failures.get(command);
    if (failure !== undefined) throw new BridgeError(command, failure);
    return value;
  }

  return {
    appInfo: () =>
      respond("appInfo", { version: "0.1.0-mock", dataDir: "/mock/data" }),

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
