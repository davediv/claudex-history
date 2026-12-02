// The folders the built app reads, compared before and after its runs
// (NFR-01): every file's content hash and modified time, and every folder's
// modified time, so a file created, changed or deleted there shows.

import { createHash } from "node:crypto";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

/** Every entry under some folders, by path. */
type Snapshot = Map<string, string>;

/** Every file and folder under `roots`. */
export function snapshot(roots: string[]): Snapshot {
  const entries: Snapshot = new Map();
  const visit = (path: string) => {
    const stat = statSync(path);
    if (stat.isDirectory()) {
      entries.set(path, `folder ${stat.mtimeMs}`);
      for (const name of readdirSync(path)) visit(join(path, name));
    } else {
      const hash = createHash("sha256").update(readFileSync(path));
      entries.set(path, `${hash.digest("hex")} ${stat.mtimeMs}`);
    }
  };
  for (const root of roots) visit(root);
  return entries;
}

/** What differs between two snapshots: entries added, changed and removed. */
export function differences(before: Snapshot, after: Snapshot): string[] {
  const found: string[] = [];
  for (const [path, entry] of after) {
    const was = before.get(path);
    if (was === undefined) found.push(`added ${path}`);
    else if (was !== entry) found.push(`changed ${path}`);
  }
  for (const path of before.keys()) {
    if (!after.has(path)) found.push(`removed ${path}`);
  }
  return found;
}
