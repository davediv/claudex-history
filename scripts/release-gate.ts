// The release gate (TEST-P5-002): one pass that checks the non-functional
// guarantees (docs/PRD.md §8) on a built app, and prints the figures to
// write beside them. One explicit command, never part of a default test run:
//
//   bun run gate                      every step, on the universal build
//   bun run gate --only network,tests the named steps: network, tests, app, bench
//   bun run gate --app <bundle>       another build of the app
//   bun run gate --minutes 10         how long the private run lasts
//   bun run gate --library-gb 1       the synthetic library the app indexes
//   bun run gate --bench-gb 5         the benchmark's library
//   bun run gate --keep               keep the work folder, to look at after
//
// Build the app first, as a release is built, with rustup's toolchain first
// on the PATH (it has the Intel target; Homebrew's Rust does not):
//
//   rustup target add x86_64-apple-darwin
//   PATH="$HOME/.cargo/bin:$PATH" bun run tauri build \
//     --target universal-apple-darwin --bundles app
//
// The steps, about 45 minutes in all:
//
//   network  NFR-07 from the code: network clients only under the updater,
//            and no request in the interface
//   tests    NFR-01, 07, 08, 09, 10, 11: the core's tests for each
//   app      NFR-01, 04, 05, 06, 07, 10, 14 on the built app, attended for
//            the panel (NFR-04): see scripts/gate/app.ts
//   bench    NFR-02, 03, 05, 06: the benchmark, built as a release is
//
// Cargo builds with half the cores unless CARGO_BUILD_JOBS says otherwise.
//
// The app runs on copies under the system's temporary folder, with a data
// folder of its own; it shares only the WebKit storage of its bundle
// identifier, as `bun run dev:fixtures` does. No copy of the app may be
// running: a second copy hands over to the first. Everything the gate starts is
// stopped when it ends, however it ends.

import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { constants, tmpdir } from "node:os";
import { join } from "node:path";
import process from "node:process";
import { parseArgs } from "node:util";
import { appChecks } from "./gate/app";
import { benchChecks } from "./gate/bench";
import { dependencyCheck, interfaceSourceCheck } from "./gate/network";
import {
  type Check,
  type Verdict,
  check,
  root,
  stopEverything,
} from "./gate/shared";
import { testChecks } from "./gate/tests";

const { values } = parseArgs({
  options: {
    app: {
      type: "string",
      default: join(
        root,
        "src-tauri/target/universal-apple-darwin/release/bundle/macos/Claudex History.app",
      ),
    },
    only: { type: "string" },
    minutes: { type: "string", default: "10" },
    "library-gb": { type: "string", default: "1" },
    "bench-gb": { type: "string", default: "5" },
    keep: { type: "boolean", default: false },
  },
});

/** A positive number given as `--name`, or the gate stops before it starts. */
function positive(name: "minutes" | "library-gb" | "bench-gb"): number {
  const number = Number(values[name]);
  if (!(number > 0)) {
    console.error(`--${name} ${values[name]} is not a positive number.`);
    process.exit(1);
  }
  return number;
}
const minutes = positive("minutes");
const libraryGb = positive("library-gb");
const benchGb = positive("bench-gb");

const STEPS: Record<string, (work: string) => Check[] | Promise<Check[]>> = {
  network: () => [dependencyCheck(), interfaceSourceCheck()],
  tests: testChecks,
  app: (work) =>
    appChecks({ app: realpathSync(values.app), work, minutes, libraryGb }),
  bench: (work) => benchChecks(benchGb, work),
};

const only =
  values.only?.split(",").map((step) => step.trim()) ?? Object.keys(STEPS);
const unknown = only.filter((step) => !(step in STEPS));
if (unknown.length > 0) {
  console.error(
    `No step ${unknown.join(", ")}: the steps are ${Object.keys(STEPS).join(", ")}.`,
  );
  process.exit(1);
}

const work = mkdtempSync(join(tmpdir(), "claudex-gate-"));
function cleanUp() {
  stopEverything();
  if (!values.keep) rmSync(work, { recursive: true, force: true });
}
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"] as const) {
  process.on(signal, () => {
    cleanUp();
    process.exit(128 + constants.signals[signal]);
  });
}

const checks: Check[] = [];
try {
  for (const step of only) {
    console.log(`\n== ${step}`);
    try {
      checks.push(...(await STEPS[step](work)));
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      checks.push(check("gate", `the ${step} step stopped`, false, message));
    } finally {
      // Nothing a step started may run on into the next one's measurements.
      stopEverything();
    }
  }
} finally {
  cleanUp();
}

const mark: Record<Verdict, string> = {
  pass: "PASS",
  fail: "FAIL",
  "not run": "----",
};
console.log("\nRelease gate");
for (const { nfr, name, verdict, detail } of checks.sort((a, b) =>
  a.nfr.localeCompare(b.nfr),
)) {
  console.log(`${mark[verdict]}  ${nfr}  ${name}\n            ${detail}`);
}
if (values.keep) console.log(`\nThe work folder is kept: ${work}`);
process.exit(checks.some(({ verdict }) => verdict === "fail") ? 1 : 0);
