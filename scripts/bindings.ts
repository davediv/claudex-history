// Generates the TypeScript types for everything that crosses the bridge from
// the Rust model (ts-rs), into src/bridge/generated.
//
//   bun scripts/bindings.ts           regenerate the committed bindings
//   bun scripts/bindings.ts --check   fail when they have drifted from Rust
//
// `bun run typecheck` runs the check, so a change to the Rust model that is
// not regenerated fails it.

import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, resolve } from "node:path";
import process from "node:process";

const root = resolve(import.meta.dirname, "..");
const committed = join(root, "src/bridge/generated");
const check = process.argv.includes("--check");

function generate(into: string): void {
  const run = spawnSync(
    "cargo",
    [
      "test",
      "--quiet",
      "--manifest-path",
      join(root, "src-tauri/Cargo.toml"),
      "--lib",
      "export_bindings",
    ],
    {
      // Run from the root so cargo reads .cargo/config.toml (TS_RS_LARGE_INT).
      cwd: root,
      env: { ...process.env, TS_RS_EXPORT_DIR: into },
      stdio: ["ignore", "ignore", "inherit"],
    },
  );
  if (run.status !== 0) {
    console.error("Generating the bridge bindings failed.");
    process.exit(run.status ?? 1);
  }
}

/** Every file under `dir`, by its path relative to `dir`, with its content. */
function files(dir: string): Map<string, string> {
  const found = new Map<string, string>();
  for (const entry of readdirSync(dir, {
    recursive: true,
    withFileTypes: true,
  })) {
    if (entry.isFile()) {
      const path = join(entry.parentPath, entry.name);
      found.set(relative(dir, path), readFileSync(path, "utf8"));
    }
  }
  return found;
}

if (!check) {
  rmSync(committed, { recursive: true, force: true });
  generate(committed);
  process.exit(0);
}

const fresh = mkdtempSync(join(tmpdir(), "claudex-bindings-"));
try {
  generate(fresh);
  const want = files(fresh);
  const have = files(committed);
  const drifted = [...new Set([...want.keys(), ...have.keys()])]
    .filter((path) => want.get(path) !== have.get(path))
    .sort();
  if (drifted.length > 0) {
    console.error(
      `The bridge bindings have drifted from the Rust model: ${drifted.join(", ")}.\n` +
        "Run `bun run bindings` and commit the result.",
    );
    process.exit(1);
  }
} finally {
  rmSync(fresh, { recursive: true, force: true });
}
