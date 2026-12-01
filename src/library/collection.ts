// Where the main window is, as the sidebar chooses it: every session, a
// project's timeline, a collection, or the stats screen (US-08, US-25,
// US-33, US-34, D-109). A collection — the starred sessions or a tag's — is
// the chip that narrows the list to it, so the list reads it as it reads a
// typed chip.

import type { FilterChip } from "../search/operators";
import { sameTag } from "../tags/names";

/** What the main area shows, as chosen in the sidebar. */
export type Place =
  | { kind: "all" }
  | { kind: "project"; id: number }
  | { kind: "starred" }
  | { kind: "tag"; tag: string }
  | { kind: "stats" };

/** Every session: where the window starts. */
export const ALL: Place = { kind: "all" };

/** Whether `a` and `b` are the same place, a tag's case aside. */
export function samePlace(a: Place, b: Place): boolean {
  switch (a.kind) {
    case "project":
      return b.kind === "project" && a.id === b.id;
    case "tag":
      return b.kind === "tag" && sameTag(a.tag, b.tag);
    default:
      return a.kind === b.kind;
  }
}

/** The chips that narrow the list to `place`'s sessions, for a collection. */
export function collectionChips(place: Place): FilterChip[] {
  switch (place.kind) {
    case "starred":
      return [{ kind: "is", value: "starred" }];
    case "tag":
      return [{ kind: "tag", value: place.tag }];
    default:
      return [];
  }
}
