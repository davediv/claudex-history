// The only module that talks to the Tauri runtime; a lint rule keeps every
// other module on the bridge client.
import { invoke, type InvokeArgs } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import type { Backend } from "./backend";
import { BridgeError } from "./error";

async function call<T>(command: string, args?: InvokeArgs): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (reason) {
    throw BridgeError.from(command, reason);
  }
}

/** The backend that calls the Rust core. */
export function createTauriBackend(): Backend {
  return {
    appInfo: () => call("app_info"),
    listen: (event, handler) =>
      listen<Parameters<typeof handler>[0]>(event, ({ payload }) =>
        handler(payload),
      ),
  };
}
