// What the release gate's steps share (scripts/release-gate.ts).

import {
  type ChildProcess,
  type SpawnOptions,
  spawn,
  spawnSync,
} from "node:child_process";
import { availableParallelism } from "node:os";
import { resolve } from "node:path";
import process from "node:process";

/** The repository's root. */
export const root = resolve(import.meta.dirname, "../..");

/** The core's manifest, for cargo. */
export const manifest = resolve(root, "src-tauri/Cargo.toml");

/** How a guarantee came out: kept, broken, or not checked on this Mac. */
export type Verdict = "pass" | "fail" | "not run";

/** One guarantee checked: its requirement, what was checked, and what was found. */
export interface Check {
  nfr: string;
  name: string;
  verdict: Verdict;
  detail: string;
}

/** A check that passes when `kept`, and fails otherwise. */
export function check(
  nfr: string,
  name: string,
  kept: boolean,
  detail: string,
): Check {
  return { nfr, name, verdict: kept ? "pass" : "fail", detail };
}

/** A check this Mac or this run could not make, and why. */
export function notRun(nfr: string, name: string, why: string): Check {
  return { nfr, name, verdict: "not run", detail: why };
}

/** The targets the app is built for (NFR-14). */
export const TARGETS = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

/**
 * The environment the gate's commands run in, with `extra` over it: cargo
 * builds with half the cores unless told otherwise, so a build never takes
 * them all.
 */
function environment(extra: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const jobs = Math.max(1, Math.floor(availableParallelism() / 2));
  return { CARGO_BUILD_JOBS: String(jobs), ...process.env, ...extra };
}

/** Runs `command` to the end: what it printed, or an error with what it said. */
export function output(
  command: string,
  args: string[],
  extra: NodeJS.ProcessEnv = {},
): string {
  const run = spawnSync(command, args, {
    encoding: "utf8",
    maxBuffer: 256 * 1024 * 1024,
    env: environment(extra),
  });
  if (run.status !== 0) {
    const said =
      `${run.stderr ?? ""}${run.stdout ?? ""}`.trim() || run.error?.message;
    throw new Error(`${command} ${args.join(" ")} failed: ${said}`);
  }
  return run.stdout;
}

/**
 * Runs `command` to the end: what it printed, whatever its exit status. For
 * the commands that exit with 1 when they find nothing, as lsof and ps do
 * for a process that has gone.
 */
export function printed(command: string, args: string[]): string {
  return spawnSync(command, args, { encoding: "utf8" }).stdout ?? "";
}

/** What stops each thing the gate started that has not ended: a process or a timer. */
const stops = new Set<() => void>();

/**
 * Keeps `stop`, to call if the gate ends first: a function that forgets it,
 * for when the thing has ended.
 */
export function onStop(stop: () => void): () => void {
  stops.add(stop);
  return () => stops.delete(stop);
}

/**
 * Starts `command` in a process group of its own, kept to stop, with every
 * process it starts in turn (cargo's test binaries), if the gate ends
 * first.
 */
export function start(
  command: string,
  args: string[],
  options: SpawnOptions,
): ChildProcess {
  const child = spawn(command, args, { ...options, detached: true });
  const forget = onStop(() => {
    if (child.pid) process.kill(-child.pid, "SIGKILL");
  });
  child.on("close", forget);
  return child;
}

/**
 * Calls `look` every `ms` until the gate ends: what looks a last time and
 * stops.
 */
export function every(ms: number, look: () => void): () => void {
  const timer = setInterval(look, ms);
  const forget = onStop(() => clearInterval(timer));
  return () => {
    look();
    clearInterval(timer);
    forget();
  };
}

/** Stops everything the gate started that is still running. */
export function stopEverything() {
  for (const stop of stops) {
    try {
      stop();
    } catch {
      // Already gone.
    }
  }
  stops.clear();
}

/**
 * Runs `command` to the end, showing what it prints as it goes: what it
 * printed, and whether it succeeded. For the long steps (the tests and the
 * benchmark), so their progress shows.
 */
export function tee(
  command: string,
  args: string[],
  extra: NodeJS.ProcessEnv = {},
): Promise<{ ok: boolean; text: string }> {
  return new Promise((done) => {
    const child = start(command, args, {
      env: environment(extra),
      stdio: ["ignore", "pipe", "pipe"],
    });
    let text = "";
    const show = (chunk: Buffer) => {
      text += chunk.toString();
      process.stdout.write(chunk);
    };
    child.stdout?.on("data", show);
    child.stderr?.on("data", show);
    child.on("error", (error) =>
      done({ ok: false, text: `${text}${error.message}` }),
    );
    child.on("close", (status) => done({ ok: status === 0, text }));
  });
}

/** The arguments that run the core's library tests named `names`, in `profile`. */
export function cargoTest(
  profile: string,
  names: string[],
  ...options: string[]
): string[] {
  return [
    "test",
    "--manifest-path",
    manifest,
    "--profile",
    profile,
    "--lib",
    "--",
    "--exact",
    ...options,
    ...names,
  ];
}
