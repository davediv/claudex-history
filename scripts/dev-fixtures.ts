// Runs the real dev build (`tauri dev`) against a copy of the fixture stores
// and a data folder of its own, so a development run never reads the real
// stores or touches the real library.
//
//   bun scripts/dev-fixtures.ts           (bun run dev:fixtures)
//   bun scripts/dev-fixtures.ts --fresh   start over: a new copy, an empty library
//
// The copy and the data folder are kept between runs, under the system's
// temporary folder, so a second launch finds its library up to date. The
// fixture repositories the sessions worked in are created first
// (fixtures/setup-repos.sh), so sessions resolve to their projects.

import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import process from "node:process";

const root = resolve(import.meta.dirname, "..");
const base = join(tmpdir(), "claudex-dev-fixtures");
const stores = join(base, "stores");
const data = join(base, "data");

if (process.argv.includes("--fresh")) {
  rmSync(base, { recursive: true, force: true });
}
if (!existsSync(stores)) {
  for (const source of ["claude", "codex"]) {
    cpSync(join(root, "fixtures", source), join(stores, source), {
      recursive: true,
      preserveTimestamps: true,
      // Never copy SQLite side files a stray open may have left.
      filter: (path) => !/\.sqlite-(wal|shm|journal)$/.test(path),
    });
  }
}
mkdirSync(data, { recursive: true });

const repos = spawnSync("sh", [join(root, "fixtures", "setup-repos.sh")], {
  stdio: "inherit",
});
if (repos.status !== 0) {
  console.error("Creating the fixture repositories failed.");
  process.exit(1);
}

// Every relocation variable is set, so the app never fills one in from the
// login shell and reaches a real store: the copy holds its own state
// database.
const env: NodeJS.ProcessEnv = {
  ...process.env,
  CLAUDE_CONFIG_DIR: join(stores, "claude"),
  CODEX_HOME: join(stores, "codex"),
  CODEX_SQLITE_HOME: join(stores, "codex"),
  CLAUDEX_DATA_DIR: data,
};

console.log(`Fixture stores: ${stores}`);
console.log(`Data folder:    ${data}`);
console.log(`Library:        ${join(data, "index.sqlite")}`);

const run = spawnSync("bun", ["run", "tauri", "dev"], {
  cwd: root,
  env,
  stdio: "inherit",
});
process.exitCode = run.status ?? 1;
