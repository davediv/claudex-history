// The benchmark (TEST-P3-001), built with the release profile as the app
// is: search (NFR-02), a large transcript's first content (NFR-03), the
// first index (NFR-05) and idle CPU (NFR-06), each read from the line it
// prints with its target and whether it was met. These are the core's
// figures: its calls timed directly, without the bridge or the window's
// drawing, in a test build that counts every allocation. The built app's
// own figures come from the app step.

import { join } from "node:path";
import { type Check, cargoTest, check, notRun, tee } from "./shared";

/** The library size needed to check the search guarantee. */
const SEARCH_TARGET_GB = 5;

/** Each guarantee, and the start of the line the benchmark prints its figure on. */
const FIGURES: [nfr: string, name: string, line: string][] = [
  [
    "NFR-02",
    `search within 100 ms at p95 on ${SEARCH_TARGET_GB} GB (the core)`,
    "search: ",
  ],
  [
    "NFR-03",
    "a 30 MB transcript's first content within 500 ms (the core)",
    "a large transcript's first content",
  ],
  [
    "NFR-05",
    "a 2.5 GB first index within 5 minutes (the core)",
    "first index of ",
  ],
  ["NFR-06", "under 1% CPU when idle (the core)", "idle CPU of the core"],
];

/**
 * Runs the benchmark on a synthetic library of `gigabytes` in `work`: a
 * check per figure, each failed if the benchmark did not finish.
 */
export async function benchChecks(
  gigabytes: number,
  work: string,
): Promise<Check[]> {
  const args = cargoTest(
    "release",
    ["perf::benchmark"],
    "--ignored",
    "--nocapture",
  );
  const { ok, text } = await tee("cargo", args, {
    CLAUDEX_BENCH_GB: String(gigabytes),
    CLAUDEX_BENCH_DIR: join(work, "bench"),
  });
  const lines = text.split("\n").map((line) => line.trim());
  return FIGURES.map(([nfr, name, start]) => {
    const line = lines.find((each) => each.startsWith(start));
    if (!ok || !line) {
      const why = ok ? "it printed no figure" : "it failed";
      return check(nfr, name, false, `the benchmark did not finish: ${why}`);
    }
    if (nfr === "NFR-02" && gigabytes < SEARCH_TARGET_GB) {
      return notRun(
        nfr,
        name,
        `the library was ${gigabytes} GB, below the ${SEARCH_TARGET_GB} GB search target: ${line}`,
      );
    }
    return check(nfr, name, /: met\)$/.test(line), line);
  });
}
