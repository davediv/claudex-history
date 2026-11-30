// The only module that talks to the Tauri runtime; a lint rule keeps every
// other module on the bridge client.
import { invoke, type InvokeArgs } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { type Backend, type Command, COMMANDS } from "./backend";
import { BridgeError } from "./error";

async function call<T>(command: Command, args?: InvokeArgs): Promise<T> {
  const name = COMMANDS[command];
  try {
    return await invoke<T>(name, args);
  } catch (reason) {
    throw BridgeError.from(name, reason);
  }
}

/** The backend that calls the Rust core. */
export function createTauriBackend(): Backend {
  return {
    appInfo: () => call("appInfo"),
    libraryProblem: () => call("libraryProblem"),
    indexStatus: () => call("indexStatus"),
    sessionPage: (filter, project, offset, limit) =>
      call("sessionPage", { filter, project, offset, limit }),
    projects: (filter) => call("projects", { filter }),
    listen: (event, handler) =>
      listen<Parameters<typeof handler>[0]>(event, ({ payload }) =>
        handler(payload),
      ),
  };
}
