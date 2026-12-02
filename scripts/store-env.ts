// Where an app run finds its stores and keeps its library, for runs on
// copies of the stores (`bun run dev:fixtures`, `bun run gate`).

import { join } from "node:path";

/**
 * The environment that points the app at `stores/claude` and `stores/codex`
 * and keeps its library in `data`. Every relocation variable is set
 * (`RELOCATION` in src-tauri/src/indexer/stores.rs), so the app never fills
 * one in from the login shell and reaches a real store: the copy holds its
 * own state database.
 */
export function storeEnv(stores: string, data: string): Record<string, string> {
  return {
    CLAUDE_CONFIG_DIR: join(stores, "claude"),
    CODEX_HOME: join(stores, "codex"),
    CODEX_SQLITE_HOME: join(stores, "codex"),
    CLAUDEX_DATA_DIR: data,
  };
}
