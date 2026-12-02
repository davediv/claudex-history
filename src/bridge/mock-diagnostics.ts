// The mock's "Copy diagnostics" (US-44, D-96): the report the core writes,
// from what the mock serves. As the core's, it holds versions and counts,
// and never a message, title, project name or folder path.
import { formatBytes } from "../ui/bytes";
import { sourceName } from "../ui/sources";
import type { Message } from "./generated/Message";
import type { Session } from "./generated/Session";
import type { Storage } from "./generated/Storage";
import type { StoreReport } from "./generated/StoreReport";

const ORIGINS: Record<StoreReport["origin"], string> = {
  default: "default folder",
  relocated: "relocated",
  extraFolder: "extra folder",
};

const plural = (count: number, word: string) =>
  `${count} ${word}${count === 1 ? "" : "s"}`;

/** `map`'s entries in order of their keys. */
const sorted = <V>(map: Map<string, V>) =>
  [...map].sort(([a], [b]) => a.localeCompare(b));

/** `counts` in a line, in order of their names: "1 headless, 8 mine". */
function listed(counts: Map<string, number>): string {
  return sorted(counts)
    .map(([key, count]) => `${count} ${key}`)
    .join(", ");
}

function add(counts: Map<string, number>, key: string, by = 1) {
  counts.set(key, (counts.get(key) ?? 0) + by);
}

/** The groups of `map`, each made when first asked for. */
function group<V>(map: Map<string, V>, key: string, make: () => V): V {
  const found = map.get(key);
  if (found !== undefined) return found;
  const made = make();
  map.set(key, made);
  return made;
}

type MockDiagnostics = {
  version: string;
  stores: StoreReport[];
  sessions: Session[];
  transcripts: Record<string, Message[]>;
  storage: Storage;
};

/** The report, laid out as the core lays it out. */
export function mockDiagnostics({
  version,
  stores,
  sessions,
  transcripts,
  storage,
}: MockDiagnostics): string {
  const lines = [
    "Claudex History diagnostics",
    `App version: ${version}`,
    "macOS: 15.1",
    "Architecture: aarch64",
    "",
    `Stores: ${stores.length}`,
  ];
  const bySource = new Map<string, Map<string, number>>();
  for (const store of stores) {
    add(
      group(bySource, store.name, () => new Map()),
      `${store.state} (${ORIGINS[store.origin]})`,
    );
  }
  for (const [name, counts] of sorted(bySource)) {
    lines.push(`- ${name}: ${listed(counts)}`);
  }

  lines.push("", `Sessions: ${sessions.length}`);
  const kinds = new Map<string, Map<string, number>>();
  for (const session of sessions) {
    add(
      group(kinds, sourceName(session.source), () => new Map()),
      session.kind,
    );
  }
  for (const [name, counts] of sorted(kinds)) {
    const total = [...counts.values()].reduce((sum, count) => sum + count, 0);
    lines.push(`- ${name}: ${total} (${listed(counts)})`);
  }

  // Records not recognised, and lines not well formed, go to the version
  // that last wrote the session.
  type Tally = { written: number; unknown: number; malformed: number };
  const versions = new Map<string, Tally>();
  for (const session of sessions) {
    const name = sourceName(session.source);
    const tally = (version: string) =>
      group(versions, `${name} ${version}`, () => ({
        written: 0,
        unknown: 0,
        malformed: 0,
      }));
    for (const version of session.cliVersions) tally(version).written += 1;
    const last = tally(session.cliVersions.at(-1) ?? "version not recorded");
    if (session.cliVersions.length === 0) last.written += 1;
    for (const { kind } of transcripts[`${session.source}:${session.id}`] ??
      []) {
      if (kind.type !== "unrecognised") continue;
      if (kind.reason === "malformed") last.malformed += 1;
      else last.unknown += 1;
    }
  }
  lines.push(
    "",
    "CLI versions seen (sessions written; then the records not recognised and the lines not well formed, by the version that last wrote the session):",
  );
  for (const [key, { written, unknown, malformed }] of sorted(versions)) {
    lines.push(
      `- ${key}: ${plural(written, "session")}; ${plural(unknown, "unrecognised record")}; ${plural(malformed, "malformed line")}`,
    );
  }

  const archive = storage.archive.map(
    (entry) => `${sourceName(entry.source)} ${formatBytes(entry.bytes)}`,
  );
  lines.push(
    "",
    `Index: ${formatBytes(storage.index)}`,
    `Archive: ${archive.length > 0 ? archive.join(", ") : "empty"}`,
  );
  return `${lines.join("\n")}\n`;
}
