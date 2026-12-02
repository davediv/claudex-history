// Regenerates the data the interface's mock backend serves
// (src/bridge/mock-data.json) from the fixture corpus, by indexing it with
// the real core: the stores found, the sessions and their transcripts, the
// diagnostics the core reports on them, and the version, sizes and default
// settings the mock serves beside them.
//
//   bun scripts/mock-data.ts      (bun run mock:data)

import { spawnSync } from "node:child_process";
import { join, resolve } from "node:path";
import process from "node:process";

const root = resolve(import.meta.dirname, "..");
const output = join(root, "src/bridge/mock-data.json");

const run = spawnSync(
  "cargo",
  [
    "test",
    "--quiet",
    "--manifest-path",
    join(root, "src-tauri/Cargo.toml"),
    "--lib",
    "indexer::tests::export_mock_data",
    "--",
    "--ignored",
    "--exact",
  ],
  {
    cwd: root,
    env: { ...process.env, MOCK_DATA_PATH: output },
    stdio: ["ignore", "ignore", "inherit"],
  },
);
if (run.status !== 0) {
  console.error("Generating the mock backend's data failed.");
  process.exitCode = 1;
} else {
  console.log(`Wrote ${output}`);
}
