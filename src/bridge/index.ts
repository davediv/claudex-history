// The one typed client every part of the interface uses to reach the core.
import { createContext, useContext, useEffect, useState } from "react";

import type { Backend } from "./backend";
import { BridgeError } from "./error";
import { createMockBackend, mockData } from "./mock";
import { withGenerated } from "./mock-generate";
import { createTauriBackend } from "./tauri";

export type { Backend, EventName, EventPayloads, Unlisten } from "./backend";
export { BridgeError } from "./error";
export { sessionKey } from "./keys";

/**
 * The backend for this build: the mock under `vite --mode mock`
 * (`bun run dev:mock`), otherwise the Rust core. The choice is made at build
 * time, so a release build carries no mock.
 */
export const backend: Backend =
  import.meta.env.MODE === "mock"
    ? createMockBackend(withGenerated(mockData, window.location.search))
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
 * every render.
 */
export function useCommand<T>(
  command: (backend: Backend) => Promise<T>,
  refresh?: unknown,
): CommandState<T> {
  const current = useBackend();
  const [state, setState] = useState<CommandState<T>>({ status: "loading" });
  useEffect(() => {
    let live = true;
    command(current).then(
      (data) => live && setState({ status: "ready", data }),
      (reason: unknown) =>
        live &&
        setState({
          status: "failed",
          error: BridgeError.from(command.name || "command", reason),
        }),
    );
    return () => {
      live = false;
    };
  }, [command, current, refresh]);
  return state;
}
