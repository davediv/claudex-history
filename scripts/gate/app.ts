// The built app, opened as a person opens it (through Launch Services) on a
// copy of the fixture stores grown by a synthetic library, and on an extra
// folder, with a data folder of its own, so nothing here touches the
// person's own stores or library. Three runs share that data folder:
//
// - The private run, native, the update check off, `--minutes` long: its
//   first index (NFR-05), no connection and no byte sent (NFR-07), the
//   panel's timing (NFR-04) and its idle CPU (NFR-06). The app is not driven
//   by automated input (D-68): whoever runs the gate presses the hotkey and
//   searches during the run, and the app logs how long each panel took to
//   show.
// - The update-check run, native, the update check on, briefly: only
//   GitHub is reached (NFR-07).
// - The rebuild run, asked to rebuild: it reads every session again
//   (NFR-10), as the other architecture's slice when this Mac can run it
//   (NFR-14): the Intel slice under Rosetta 2 on Apple Silicon.
//
// A run that stops is reported, and the others still run. Then every file
// in the stores and the extra folder is as it was, and none was added
// (NFR-01); and the bundle is built for both architectures and macOS 13
// (NFR-14).

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { BlockList, isIPv6 } from "node:net";
import { join } from "node:path";
import process from "node:process";
import { Database } from "bun:sqlite";
import { storeEnv } from "../store-env";
import { differences, snapshot } from "./files";
import {
  type Check,
  TARGETS,
  cargoTest,
  check,
  every,
  notRun,
  onStop,
  output,
  printed,
  root,
  start,
  stopEverything,
} from "./shared";

const config = JSON.parse(
  readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"),
) as {
  identifier: string;
  bundle: { macOS: { minimumSystemVersion: string } };
};

/** The bundle identifier, which names the files of the app's WebKit network process. */
const IDENTIFIER = config.identifier;

/** The oldest macOS the app runs on (NFR-14). */
const MINIMUM_MACOS = config.bundle.macOS.minimumSystemVersion;

/**
 * Where GitHub publishes its address ranges, and those of the services the
 * update check reaches (D-66): `web` holds github.com, which serves the
 * feed, and githubusercontent.com, which serves the release's files; `api`
 * holds api.github.com. github.com answers from a different address on
 * each lookup, so a connection is told by its range, not by a lookup.
 */
const GITHUB_META = "https://api.github.com/meta";
const GITHUB_SERVICES = ["web", "api"];

/** The targets (docs/PRD.md §8): a first index, idle CPU and the panel. */
const FIRST_INDEX_S = 300;
const IDLE_CPU_PERCENT = 1;
const PANEL_MS = 150;

const GB = 1024 ** 3;

/** How long the update-check run lasts, in seconds. */
const UPDATE_RUN_S = 90;

/** How long, at the end of the private run, its idle CPU is measured, in seconds: half a shorter run. */
const IDLE_S = 180;

/** How long the rebuild run may take to read every session again. */
const REBUILD_LIMIT_MS = 10 * 60_000;

/**
 * How long after it opens the app starts the WebKit processes of its
 * windows. Nothing ties a WebKit process to the app that asked for it, so
 * those that start in this time are taken to be the app's.
 */
const LAUNCH_MS = 30_000;

/** An address on this Mac. */
const LOOPBACK = /^(?:127\.|::1$|::ffff:127\.)/;

/** The architectures, as `open --arch` names them, and the Macs that run them natively. */
const CHIPS = { arm64: "Apple Silicon", x86_64: "Intel" } as const;
type Arch = keyof typeof CHIPS;

export interface AppOptions {
  /** The built app bundle, by its real path. */
  app: string;
  /** A folder of the gate's own, deleted after it. */
  work: string;
  /** How long the private run lasts. */
  minutes: number;
  /** The synthetic library added to the stores, so the app has a first index to do. */
  libraryGb: number;
}

/** The folders the runs read and write, and what they hold. */
interface Workspace {
  stores: string;
  extra: string;
  data: string;
  /** The sessions the app must end with. */
  sessions: number;
  /** The bytes of the synthetic library, as a reader reads them. */
  bytes: number;
}

/** What every run needs. */
interface Gate {
  options: AppOptions;
  /** The app's executable, by name. */
  executable: string;
  workspace: Workspace;
  /** This Mac's version of macOS. */
  macOS: string;
  /** This Mac's own architecture. */
  arch: Arch;
}

/** Runs the core's preparation for the gate (src-tauri/src/perf/gate.rs) with `vars`. */
function prepare(vars: Record<string, string>): string {
  const args = cargoTest(
    "release",
    ["perf::gate::prepare"],
    "--ignored",
    "--nocapture",
  );
  return output("cargo", args, vars);
}

/** Copies the fixture stores into `work`, grows them by `gigabytes`, and makes the extra and data folders. */
function makeWorkspace(work: string, gigabytes: number): Workspace {
  const folders = {
    stores: join(work, "stores"),
    extra: join(work, "extra"),
    data: join(work, "data"),
  };
  const said = prepare({
    CLAUDEX_GATE_STORES: folders.stores,
    CLAUDEX_GATE_GB: String(gigabytes),
    CLAUDEX_GATE_EXTRA: folders.extra,
    CLAUDEX_GATE_DATA: folders.data,
  });
  const [, sessions, bytes] =
    /gate: expect (\d+) sessions in (\d+) bytes/.exec(said) ?? [];
  if (!sessions) {
    throw new Error(`no session count from the preparation: ${said}`);
  }
  return { ...folders, sessions: Number(sessions), bytes: Number(bytes) };
}

/** Sets the update check in the data folder, and with `rebuild` asks for a rebuild at the next launch. */
function setUp(
  workspace: Workspace,
  { updateCheck = false, rebuild = false } = {},
) {
  prepare({
    CLAUDEX_GATE_DATA: workspace.data,
    CLAUDEX_GATE_UPDATE_CHECK: updateCheck ? "1" : "0",
    CLAUDEX_GATE_REBUILD: rebuild ? "1" : "0",
  });
}

/** How far the app has got with its library: sessions, those not read yet, and those without a current archive copy. */
interface Progress {
  sessions: number;
  unread: number;
  unarchived: number;
}

function progress(workspace: Workspace): Progress {
  // Not read-only: before the app opens its library, which is in WAL mode,
  // there is no shared-memory file, and only a writer may make one. The
  // gate's poll only reads.
  const db = new Database(join(workspace.data, "index.sqlite"), {
    readwrite: true,
    create: false,
  });
  try {
    return db
      .query(
        `SELECT count(*) AS sessions,
           coalesce(sum(reader_version IS NULL), 0) AS unread,
           coalesce(sum(archived_path IS NOT file_path OR archived_size IS NOT file_size
             OR archived_modified IS NOT file_modified), 0) AS unarchived
         FROM sessions`,
      )
      .get() as Progress;
  } finally {
    db.close();
  }
}

/** Every session the workspace holds is in the library and read; with `archived`, each has a current archive copy. */
function complete(workspace: Workspace, { archived = false } = {}): boolean {
  const now = progress(workspace);
  return (
    now.sessions === workspace.sessions &&
    now.unread === 0 &&
    (!archived || now.unarchived === 0)
  );
}

/** Waits up to `limitMs` from `since` for `done`: when it came, in ms from `since`. */
async function until(
  done: () => boolean,
  since: number,
  limitMs: number,
): Promise<number | undefined> {
  while (Date.now() - since < limitMs) {
    if (done()) return Date.now() - since;
    await Bun.sleep(2_000);
  }
  return undefined;
}

/** Every process running now: its pid and command. */
function processes(): [pid: number, command: string][] {
  return output("ps", ["-axo", "pid=,command="])
    .split("\n")
    .map((line) => /^\s*(\d+)\s+(.*)$/.exec(line))
    .filter((match) => match !== null)
    .map(([, pid, command]) => [Number(pid), command]);
}

/** The copies of the app running now, of any build: a second copy would hand over to the first. */
function copies(executable: string): [pid: number, command: string][] {
  return processes().filter(([, command]) =>
    command.endsWith(`/${executable}`),
  );
}

/** Fails when a copy of the app runs, which a copy the gate opens would hand over to. */
function noCopyRunning(executable: string) {
  const running = copies(executable)[0];
  if (running) {
    throw new Error(
      `a copy of the app is running (${running[1]}): quit it first`,
    );
  }
}

/** The WebKit processes running now, by pid. */
function webkitProcesses(): Map<number, string> {
  const found = new Map<number, string>();
  for (const [pid, command] of processes()) {
    const name = /\/(com\.apple\.WebKit\.\w+)$/.exec(command)?.[1];
    if (name) found.set(pid, name);
  }
  return found;
}

/** A value from the app bundle's Info.plist. */
function plistValue(app: string, key: string): string {
  const plist = join(app, "Contents/Info.plist");
  return output("plutil", ["-extract", key, "raw", plist]).trim();
}

/** A copy of the app opened for a run. */
interface Run {
  pid: number;
  log: string;
  opened: number;
  /** Forgets the app as something to stop, once it has quit. */
  forget: () => void;
}

/**
 * Opens the app in the background, as Finder would, on the workspace, as
 * the `arch` slice. No copy may run before, so the one that starts is the
 * gate's.
 */
async function open(gate: Gate, arch: Arch, name: string): Promise<Run> {
  const { workspace, executable } = gate;
  noCopyRunning(executable);
  const log = join(workspace.data, `${name}.log`);
  const args = ["-n", "-g", "-F", "--arch", arch];
  args.push("--stdout", log, "--stderr", log);
  for (const [key, value] of Object.entries(
    storeEnv(workspace.stores, workspace.data),
  )) {
    args.push("--env", `${key}=${value}`);
  }
  output("open", [...args, gate.options.app]);
  const opened = Date.now();
  while (Date.now() - opened < 20_000) {
    const pid = copies(executable)[0]?.[0];
    if (pid !== undefined) {
      const forget = onStop(() => process.kill(pid, "SIGKILL"));
      return { pid, log, opened, forget };
    }
    await Bun.sleep(250);
  }
  // It may start yet: it must not outlive the gate.
  onStop(() => {
    for (const [pid] of copies(executable)) process.kill(pid, "SIGKILL");
  });
  throw new Error(`the app did not start as ${arch} within 20 s`);
}

/** Quits the run's app, and waits until it has. */
async function quit(run: Run) {
  try {
    process.kill(run.pid, "SIGTERM");
  } catch {
    // Already gone.
  }
  for (let waited = 0; waited < 10_000 && alive(run.pid); waited += 250) {
    await Bun.sleep(250);
  }
  if (alive(run.pid)) process.kill(run.pid, "SIGKILL");
  run.forget();
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

/** The files process `pid` has open, by name; none once it has gone. */
function openFiles(pid: number): string {
  return printed("lsof", ["-p", String(pid), "-Fn"]);
}

/**
 * The app's processes through a run, looked for every 5 s while it runs:
 * the app, and the WebKit processes that started as it opened. Its WebKit
 * network process, which makes the window's requests, is known for sure,
 * whenever it starts: its files are named by the app's bundle identifier.
 */
class Family {
  private helpers = new Map<number, string>();
  private networking = new Set<number>();
  /** Looks a last time, and stops looking. */
  readonly stop = every(5_000, () => this.look());

  constructor(
    private run: Run,
    private before: Set<number>,
  ) {
    this.look();
  }

  look() {
    const launching = Date.now() - this.run.opened < LAUNCH_MS;
    for (const [pid, name] of webkitProcesses()) {
      if (this.before.has(pid) || this.networking.has(pid)) continue;
      if (name.endsWith("Networking") && openFiles(pid).includes(IDENTIFIER)) {
        this.networking.add(pid);
        this.helpers.set(pid, name);
      } else if (launching) {
        this.helpers.set(pid, name);
      }
    }
  }

  /** Those that can open a connection: the app and its WebKit network process. */
  connecting(): number[] {
    return [this.run.pid, ...this.networking];
  }

  /** Every one, named. */
  all(): [pid: number, name: string][] {
    return [[this.run.pid, "the app"], ...this.helpers];
  }
}

/** The CPU time used so far by each of the processes `pids` still running, in seconds, by pid. */
function cpuTimes(pids: number[]): Map<number, number> {
  const times = new Map<number, number>();
  const listed = printed("ps", ["-o", "pid=,time=", "-p", pids.join(",")]);
  for (const line of listed.split("\n")) {
    const [pid, time] = line.trim().split(/\s+/);
    if (!time) continue;
    const seconds = time
      .split(":")
      .reduce((total, part) => total * 60 + Number(part), 0);
    times.set(Number(pid), seconds);
  }
  return times;
}

/** A connection seen: the process, the protocol and the remote address. */
interface Connection {
  name: string;
  pid: number;
  protocol: string;
  host: string;
}

/** The connections seen, each once by its process and remote address. */
type Seen = Map<string, Connection>;

function see(seen: Seen, connection: Connection) {
  seen.set(`${connection.pid} ${connection.host}`, connection);
}

/**
 * nettop recording every process's sockets once a second for `seconds`,
 * then ending by itself, so nothing it saw is left in its buffer. A socket
 * opened and closed between two samples is not listed, but its bytes stay
 * in its process's counters, which run from the process's start.
 */
class Nettop {
  private bytes = new Map<number, number>();
  private samples = 0;
  private rest = "";
  private owner = { name: "", pid: 0 };
  private ended: Promise<number | null>;

  constructor(
    private seconds: number,
    private seen: Seen,
  ) {
    const child = start(
      "nettop",
      ["-L", String(seconds), "-n", "-x", "-s", "1"],
      { stdio: ["ignore", "pipe", "ignore"] },
    );
    this.ended = new Promise((done) => child.on("close", done));
    child.stdout?.on("data", (chunk: Buffer) => {
      const lines = (this.rest + chunk.toString()).split("\n");
      this.rest = lines.pop() ?? "";
      for (const line of lines) this.read(line);
    });
  }

  /** A row: a sample's header, a process (`name.pid`), or a socket of the last process. */
  private read(line: string) {
    if (line.startsWith("time,")) {
      this.samples += 1;
      return;
    }
    const fields = line.split(",");
    const field = fields[1] ?? "";
    const socket = /^(tcp|udp)([46]) (.+)<->(.+)$/.exec(field);
    if (!socket) {
      const owner = /^(.+)\.(\d+)$/.exec(field);
      if (owner) {
        this.owner = { name: owner[1], pid: Number(owner[2]) };
        // Its bytes in and out, so far.
        const total = Number(fields[4] || 0) + Number(fields[5] || 0);
        this.bytes.set(this.owner.pid, total);
      }
      return;
    }
    const [, kind, version, , remote] = socket;
    // An unconnected socket has no remote end: `*:*` or `*.*`.
    if (remote.startsWith("*")) return;
    const end = remote.lastIndexOf(version === "4" ? ":" : ".");
    const host = remote.slice(0, end).replace(/%.*$/, "");
    see(this.seen, { ...this.owner, protocol: `${kind}${version}`, host });
  }

  /** Waits for nettop to end: why its recording is not whole, if it is not. */
  async finished(): Promise<string | undefined> {
    const status = await this.ended;
    return status === 0 && this.samples >= this.seconds - 5
      ? undefined
      : `nettop recorded ${this.samples} of ${this.seconds} samples`;
  }

  /** The bytes the processes `pids` sent and received, over every socket. */
  traffic(pids: number[]): number {
    return pids.reduce((sum, pid) => sum + (this.bytes.get(pid) ?? 0), 0);
  }
}

/**
 * Looks for the internet sockets of the processes `pids` every 200 ms with
 * lsof, into `seen`: a connection nettop's one-second samples miss is
 * caught here, with its remote address. Gives what looks a last time and
 * stops.
 */
function watchSockets(pids: () => number[], seen: Seen): () => void {
  return every(200, () => {
    const listed = printed("lsof", [
      ...["-nP", "-a", "-i", "-p", pids().join(",")],
      ...["-F", "pcPn"],
    ]);
    let owner = { name: "", pid: 0, protocol: "" };
    for (const line of listed.split("\n")) {
      const [field, value] = [line[0], line.slice(1)];
      if (field === "p") owner = { ...owner, pid: Number(value) };
      else if (field === "c") owner = { ...owner, name: value };
      else if (field === "P") owner = { ...owner, protocol: value };
      else if (field === "n" && value.includes("->")) {
        const remote = value.split("->")[1];
        const host = remote
          .slice(0, remote.lastIndexOf(":"))
          .replace(/^\[|\]$/g, "");
        see(seen, { ...owner, protocol: owner.protocol.toLowerCase(), host });
      }
    }
  });
}

/** The app opened natively and watched by nettop for `seconds`. */
class Watched {
  private constructor(
    readonly run: Run,
    readonly family: Family,
    private nettop: Nettop,
    private seen: Seen,
    private stopSockets?: () => void,
  ) {}

  /** With `closely`, lsof also looks for its sockets every 200 ms. */
  static async open(
    gate: Gate,
    name: string,
    seconds: number,
    { closely = false } = {},
  ) {
    const seen: Seen = new Map();
    const nettop = new Nettop(seconds, seen);
    const before = new Set(webkitProcesses().keys());
    const run = await open(gate, gate.arch, name);
    const family = new Family(run, before);
    const stopSockets = closely
      ? watchSockets(() => family.connecting(), seen)
      : undefined;
    return new Watched(run, family, nettop, seen, stopSockets);
  }

  /**
   * Waits for nettop to end, then quits the app: the connections the app
   * was seen to make, the bytes it sent and received, why nettop's
   * recording is not whole if it is not, and whether the app was still
   * running.
   */
  async finish() {
    const shortfall = await this.nettop.finished();
    this.family.stop();
    this.stopSockets?.();
    const pids = this.family.connecting();
    const found = [...this.seen.values()].filter(
      ({ pid, host }) => pids.includes(pid) && !LOOPBACK.test(host),
    );
    const traffic = this.nettop.traffic(pids);
    const up = alive(this.run.pid);
    await quit(this.run);
    return { found, traffic, shortfall, up };
  }
}

const describe = (found: Connection[]) =>
  found
    .map(
      ({ name, pid, protocol, host }) => `${name}.${pid} ${protocol} ${host}`,
    )
    .join("; ");

/** GitHub's published address ranges for the services the update check reaches. */
async function githubRanges(): Promise<BlockList> {
  const response = await fetch(GITHUB_META);
  if (!response.ok) throw new Error(`${GITHUB_META}: ${response.status}`);
  const meta = (await response.json()) as Record<string, string[]>;
  const ranges = new BlockList();
  for (const cidr of GITHUB_SERVICES.flatMap((service) => meta[service])) {
    const [network, prefix] = cidr.split("/");
    ranges.addSubnet(
      network,
      Number(prefix),
      isIPv6(network) ? "ipv6" : "ipv4",
    );
  }
  return ranges;
}

/** Whether the screen is locked, when nobody can press the hotkey. */
function screenLocked(): boolean {
  return /"CGSSessionScreenIsLocked"=Yes/.test(
    output("ioreg", ["-n", "Root", "-d1"]),
  );
}

/** The panel timings the app logged (`shown` in src-tauri/src/panel.rs), in milliseconds. */
function panelTimings(run: Run): number[] {
  const log = readFileSync(run.log, "utf8");
  return [...log.matchAll(/quick-search panel was on screen (\d+) ms/g)].map(
    ([, ms]) => Number(ms),
  );
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(0)} s`;

const named = (processes: [pid: number, name: string][]) =>
  processes.map(([pid, name]) => `${name} (${pid})`).join(", ");

/** The private run: the update check off, `minutes` long, watched by nettop. */
async function privateRun(gate: Gate): Promise<Check[]> {
  const { options, workspace } = gate;
  const length = options.minutes * 60;
  const idleS = Math.min(IDLE_S, Math.floor(length / 2));
  const busyMs = (length - idleS) * 1000;
  // nettop outlasts the run by a little, so it sees the app to its end.
  const watched = await Watched.open(gate, "private", length + 15);
  const { run, family } = watched;
  const attended = !screenLocked();
  console.log(
    attended
      ? `\n  The app is open on a test library for ${options.minutes} minutes. In the first ${seconds(busyMs)},` +
          "\n  press the quick-search hotkey (⌥⇧Space) a few times and search from the panel and" +
          "\n  the window; then leave it alone while its idle CPU is measured.\n"
      : `\n  The screen is locked: the app runs ${options.minutes} minutes unattended, and the panel is not timed.\n`,
  );

  const read = await until(() => complete(workspace), run.opened, busyMs);
  const archived = await until(
    () => complete(workspace, { archived: true }),
    run.opened,
    busyMs,
  );
  await Bun.sleep(Math.max(0, run.opened + busyMs - Date.now()));
  family.look();
  const measured = family.all();
  const cpuBefore = cpuTimes(measured.map(([pid]) => pid));
  await Bun.sleep(idleS * 1000);
  const cpuAfter = cpuTimes(measured.map(([pid]) => pid));
  const { found, traffic, shortfall, up } = await watched.finish();
  const timings = panelTimings(run);
  const now = progress(workspace);

  // Only the processes running at both ends of the idle minutes are
  // counted: one that ended took its CPU time with it.
  const counted = measured.filter(
    ([pid]) => cpuBefore.has(pid) && cpuAfter.has(pid),
  );
  const ended = measured.filter(([pid]) => !counted.some(([is]) => is === pid));
  const used = counted.reduce(
    (sum, [pid]) => sum + (cpuAfter.get(pid) ?? 0) - (cpuBefore.get(pid) ?? 0),
    0,
  );
  const idle = (used / idleS) * 100;
  const scaled =
    read === undefined
      ? undefined
      : (read / 1000) * ((2.5 * GB) / workspace.bytes);
  const searched = timings.length > 0 ? " and was searched" : "";
  const panel = `the panel within ${PANEL_MS} ms of the hotkey (release build)`;
  return [
    check(
      "NFR-07",
      "no connection with the update check off (release build)",
      shortfall === undefined && found.length === 0 && traffic === 0,
      shortfall ??
        (found.length > 0 || traffic > 0
          ? `${traffic} bytes sent and received; connections: ${describe(found) || "none caught open"}`
          : `${options.minutes} min of nettop: no connection and no byte from the app or its WebKit network process while it indexed ${now.sessions} sessions${searched}`),
    ),
    check(
      "NFR-05",
      "a first index within 5 minutes for 2.5 GB (release build)",
      scaled !== undefined && scaled <= FIRST_INDEX_S,
      read === undefined || scaled === undefined
        ? `only ${now.sessions - now.unread} of ${workspace.sessions} sessions read`
        : `${workspace.sessions} sessions, ${(workspace.bytes / GB).toFixed(2)} GB, read in ${seconds(read)}, so 2.5 GB in about ${scaled.toFixed(0)} s`,
    ),
    check(
      "NFR-06",
      "under 1% CPU when idle (release build)",
      archived !== undefined &&
        idle < IDLE_CPU_PERCENT &&
        counted.some(([pid]) => pid === run.pid),
      archived === undefined
        ? `the first index was not done and archived before the idle minutes (${now.unarchived} sessions without a copy)`
        : `${idle.toFixed(2)}% of one core over ${seconds(idleS * 1000)}, after indexing and archiving were done, for ${named(counted)}` +
            (ended.length > 0
              ? `; not counted, as they ended during it: ${named(ended)}`
              : "") +
            (attended ? "" : "; the screen was locked"),
    ),
    check(
      "NFR-14",
      `launches on ${CHIPS[gate.arch]} (release build)`,
      up && now.sessions > now.unread,
      `opened natively on macOS ${gate.macOS}, ${up ? "running" : "gone"} at the end, and read ${now.sessions - now.unread} sessions`,
    ),
    timings.length === 0
      ? notRun(
          "NFR-04",
          panel,
          attended
            ? "the hotkey was not pressed during the run"
            : "the screen was locked",
        )
      : check(
          "NFR-04",
          panel,
          Math.max(...timings) <= PANEL_MS,
          `${timings.length} presses: ${timings.join(", ")} ms`,
        ),
  ];
}

/** The update-check run: the update check on, briefly, watched by nettop and lsof; only GitHub may be reached. */
async function updateRun(gate: Gate): Promise<Check[]> {
  setUp(gate.workspace, { updateCheck: true });
  const watched = await Watched.open(gate, "update", UPDATE_RUN_S, {
    closely: true,
  });
  const { found, traffic, shortfall } = await watched.finish();

  const name =
    "with the update check on, only GitHub is reached (release build)";
  if (shortfall) return [check("NFR-07", name, false, shortfall)];
  if (found.length === 0) {
    const why =
      traffic === 0
        ? "no connection and no byte: is this Mac online?"
        : `${traffic} bytes sent and received, but no connection was caught open to name its host`;
    return [notRun("NFR-07", name, why)];
  }
  const ranges = await githubRanges().catch((error: Error) => error);
  if (ranges instanceof Error) {
    const why = `GitHub's address ranges: ${ranges.message}; seen: ${describe(found)}`;
    return [notRun("NFR-07", name, why)];
  }
  const others = found.filter(
    ({ host }) => !ranges.check(host, isIPv6(host) ? "ipv6" : "ipv4"),
  );
  return [
    check(
      "NFR-07",
      name,
      others.length === 0,
      others.length === 0
        ? `only GitHub: ${describe(found)}`
        : `not GitHub: ${describe(others)}`,
    ),
  ];
}

/** Whether this Mac runs Intel code: natively, or under Rosetta 2 once it is installed. */
function runsIntel(): boolean {
  return spawnSync("arch", ["-x86_64", "/usr/bin/true"]).status === 0;
}

/**
 * The rebuild run: asked to rebuild, the app reads every session again
 * (NFR-10), as the Intel slice under Rosetta 2 on an Apple Silicon Mac that
 * has it (NFR-14), and natively otherwise.
 */
async function rebuildRun(gate: Gate): Promise<Check[]> {
  const other: Arch = gate.arch === "arm64" ? "x86_64" : "arm64";
  const translated = other === "x86_64" && runsIntel();
  const arch = translated ? other : gate.arch;
  setUp(gate.workspace, { rebuild: true });
  const run = await open(gate, arch, "rebuild");
  const rosetta = openFiles(run.pid).includes("/rosetta/");
  const took = await until(
    () => complete(gate.workspace),
    run.opened,
    REBUILD_LIMIT_MS,
  );
  const up = alive(run.pid);
  const now = progress(gate.workspace);
  await quit(run);

  const slice = `the ${arch} slice ${translated ? "under Rosetta 2" : "natively"}`;
  const launches = `launches on ${CHIPS[other]} (release build)`;
  return [
    check(
      "NFR-10",
      "a rebuild restores every session (release build)",
      took !== undefined,
      took === undefined
        ? `${now.unread} of ${now.sessions} sessions still unread after ${seconds(REBUILD_LIMIT_MS)}`
        : `all ${now.sessions} sessions read again in ${seconds(took)}, from the stores and the archive, by ${slice}`,
    ),
    translated
      ? check(
          "NFR-14",
          launches,
          rosetta && up && took !== undefined,
          `${rosetta ? slice : `the ${arch} slice, NOT translated,`} on macOS ${gate.macOS}, ${up ? "running" : "gone"} at the end; not tried on an Intel Mac`,
        )
      : notRun(
          "NFR-14",
          launches,
          gate.arch === "arm64"
            ? "Rosetta 2 is not installed on this Mac"
            : "this is an Intel Mac",
        ),
  ];
}

/** What the bundle was built for: both architectures, and macOS 13 or later. */
function builtFor(gate: Gate): Check[] {
  const { app } = gate.options;
  const binary = join(app, "Contents/MacOS", gate.executable);
  const archs = output("lipo", ["-archs", binary]).trim().split(/\s+/).sort();
  const minimum = plistValue(app, "LSMinimumSystemVersion");
  const slices = [
    ...output("vtool", ["-show-build", binary]).matchAll(/minos (\S+)/g),
  ].map(([, version]) => version);
  const wanted = TARGETS.map((target) =>
    target.split("-")[0].replace("aarch64", "arm64"),
  ).sort();
  const built =
    archs.join(" ") === wanted.join(" ") &&
    minimum === MINIMUM_MACOS &&
    slices.length === archs.length &&
    slices.every((version) => version === MINIMUM_MACOS);
  const major = (version: string) => version.split(".")[0];
  const oldest = `launches on macOS ${MINIMUM_MACOS} (release build)`;
  const host = `this Mac runs macOS ${gate.macOS}`;
  return [
    check(
      "NFR-14",
      `built for Apple Silicon and Intel, macOS ${MINIMUM_MACOS} or later (release build)`,
      built,
      `slices ${archs.join(", ")}; minimum ${minimum} in Info.plist, ${slices.join(" and ")} in the binary`,
    ),
    major(gate.macOS) === major(MINIMUM_MACOS)
      ? check("NFR-14", oldest, true, host)
      : notRun("NFR-14", oldest, host),
  ];
}

/** The bundle checked and the app's runs, each on its own: one that stops leaves the rest to run. */
const PARTS: [
  name: string,
  part: (gate: Gate) => Check[] | Promise<Check[]>,
][] = [
  ["the bundle check", builtFor],
  ["the private run", privateRun],
  ["the update-check run", updateRun],
  ["the rebuild run", rebuildRun],
];

/** Every run of the built app, then the stores and the extra folder compared with before. */
export async function appChecks(options: AppOptions): Promise<Check[]> {
  const executable = plistValue(options.app, "CFBundleExecutable");
  noCopyRunning(executable);

  console.log(
    `  Preparing ${options.libraryGb} GB of sessions (the first time builds the core as a release is built)…`,
  );
  const workspace = makeWorkspace(options.work, options.libraryGb);
  const gate: Gate = {
    options,
    executable,
    workspace,
    macOS: output("sw_vers", ["-productVersion"]).trim(),
    arch:
      printed("sysctl", ["-in", "hw.optional.arm64"]).trim() === "1"
        ? "arm64"
        : "x86_64",
  };
  const roots = [
    join(workspace.stores, "claude"),
    join(workspace.stores, "codex"),
    workspace.extra,
  ];
  const before = snapshot(roots);

  const checks: Check[] = [];
  for (const [name, part] of PARTS) {
    try {
      checks.push(...(await part(gate)));
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      checks.push(check("gate", `${name} stopped`, false, message));
    } finally {
      // Nothing a run started may run on into the next.
      stopEverything();
    }
  }

  const changed = differences(before, snapshot(roots));
  checks.push(
    check(
      "NFR-01",
      "nothing in the stores or the extra folder changed (release build)",
      changed.length === 0,
      changed.length === 0
        ? `${before.size} files and folders, Codex's state database included, as they were after the runs`
        : changed.slice(0, 10).join(", "),
    ),
  );
  return checks;
}
