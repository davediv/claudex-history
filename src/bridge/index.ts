// The one typed client every part of the interface uses to reach the core.
import { createContext, useContext, useEffect, useState } from "react";

import type { Backend, EventName, EventPayloads, Unlisten } from "./backend";
import { BridgeError } from "./error";
import { useLatest } from "../ui/useLatest";
import { createMockBackend, mockData } from "./mock";
import { withFirstRun } from "./mock-firstrun";
import { withGenerated } from "./mock-generate";
import { withTheme } from "./mock-url";
import { createTauriBackend } from "./tauri";

export type { Backend, EventName, EventPayloads, Unlisten } from "./backend";
export { BridgeError } from "./error";
export { sessionKey } from "./keys";

/**
 * The backend for this build: the mock under `vite --mode mock`
 * (`bun run dev:mock`), its data as the address asks, otherwise the Rust
 * core. The choice is made at build time, so a release build carries no
 * mock.
 */
export const backend: Backend =
  import.meta.env.MODE === "mock"
    ? createMockBackend(
        withTheme(
          {
            ...withGenerated(mockData, window.location.search),
            ...withFirstRun(mockData, window.location.search),
          },
          window.location.search,
        ),
      )
    : createTauriBackend();

/** Provides the backend to components; tests provide a mock. */
export const BackendContext = createContext<Backend>(backend);

/** The backend components call. */
export function useBackend(): Backend {
  return useContext(BackendContext);
}

/** Where a command's call has got. */
export type CommandState<T> =
  | { status: "loading" }
  | { status: "ready"; data: T }
  | { status: "failed"; error: BridgeError };

/**
 * Calls `command` on the backend and follows its result, calling it again
 * whenever `refresh` changes; until a new result arrives, the last one
 * stays. `command` must keep its identity between renders (define it
 * outside the component, or with `useCallback`), or it is called again on
 * every render. Its `signal` aborts once a newer call or unmounting
 * supersedes it, so a command of several calls can stop early.
 */
export function useCommand<T>(
  command: (backend: Backend, signal: AbortSignal) => Promise<T>,
  refresh?: unknown,
): CommandState<T> {
  const current = useBackend();
  const [state, setState] = useState<CommandState<T>>({ status: "loading" });
  useEffect(() => {
    const superseded = new AbortController();
    const live = () => !superseded.signal.aborted;
    command(current, superseded.signal).then(
      (data) => live() && setState({ status: "ready", data }),
      (reason: unknown) =>
        live() &&
        setState({
          status: "failed",
          error: BridgeError.from(command.name || "command", reason),
        }),
    );
    return () => superseded.abort();
  }, [command, current, refresh]);
  return state;
}

/**
 * Calls `handler` with each `event` the core sends while the component is
 * mounted. `handler` may change between renders; the latest one is called.
 */
export function useCoreEvent<E extends EventName>(
  event: E,
  handler: (payload: EventPayloads[E]) => void,
): void {
  const current = useBackend();
  const latest = useLatest(handler);
  useEffect(() => {
    let live = true;
    let unlisten: Unlisten | undefined;
    current
      .listen(event, (payload) => {
        if (live) latest.current(payload);
      })
      .then((stop) => (live ? (unlisten = stop) : stop()))
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, [current, event, latest]);
}

/**
 * What the core holds for `event`, followed as it changes, and a setter for
 * an answer that brings a newer value. It subscribes before asking with
 * `ask`, so no change is missed, and an event that arrives first wins over
 * the answer to the question. With `select`, it keeps only that part, so a
 * component re-renders only when the part changes. `ask` and `select` must
 * keep their identity between renders. Until an answer comes, it is null.
 */
export function useFollowed<E extends EventName, T = EventPayloads[E]>(
  event: E,
  ask: (backend: Backend) => Promise<EventPayloads[E]>,
  select: (payload: EventPayloads[E]) => T = (payload) =>
    payload as unknown as T,
): [T | null, (value: T) => void] {
  const current = useBackend();
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    let live = true;
    let heard = false;
    let unlisten: Unlisten | undefined;
    current
      .listen(event, (next) => {
        heard = true;
        if (live) setValue(select(next));
      })
      .then((stop) => {
        if (!live) return stop();
        unlisten = stop;
        return ask(current).then((answer) => {
          if (live && !heard) setValue(select(answer));
        });
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
    // `select` is fixed for a component's life, as documented.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [current, event, ask]);
  return [value, setValue];
}
