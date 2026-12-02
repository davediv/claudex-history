// The first run in the mock build (`bun run dev:mock`), as a fresh install
// meets it (US-41, US-42): `?firstrun=both` finds both stores,
// `?firstrun=one` only Claude Code's, and `?firstrun=none` neither, so it
// offers to add a folder. Indexing is under way behind it. Everything is the
// fixture corpus's (D-98).

import type { IndexStatus } from "./generated/IndexStatus";
import type { Source } from "./generated/Source";
import type { MockData, MockOptions } from "./mock";

/** The stores each variant finds. */
const FOUND: Record<string, Source[]> = {
  both: ["claudeCode", "codex"],
  one: ["claudeCode"],
  none: [],
};

/**
 * The mock's options for the first run `search` asks for, before it is
 * finished; none when it asks for none.
 */
export function withFirstRun(data: MockData, search: string): MockOptions {
  const found = FOUND[new URLSearchParams(search).get("firstrun") ?? ""];
  if (!found) return {};
  const stores = data.indexStatus.stores.map((store) =>
    found.includes(store.source)
      ? store
      : { ...store, state: "missing" as const, sessions: 0 },
  );
  const library = data.library.filter((row) => found.includes(row.source));
  const projects = data.projects.filter((project) =>
    library.some((row) => row.projectId === project.id),
  );
  const total = stores.reduce((sum, store) => sum + store.sessions, 0);
  // A third of the way through its first run.
  const done = Math.floor(total / 3);
  const indexStatus: IndexStatus = {
    ...data.indexStatus,
    stores,
    running: total > 0,
    progress: total > 0 ? { job: "index", done, total } : null,
    written: done,
    lastRun: null,
  };
  return {
    settings: { firstRunDone: false },
    indexStatus,
    library,
    projects,
  };
}
