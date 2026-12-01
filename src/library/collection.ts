// The collections the sidebar lists sessions by besides projects: the
// starred ones and each tag (US-33, US-34). Each is the chip that narrows
// the list to it, so the list, the search and the panel read it alike.

import type { FilterChip } from "../search/operators";

/** Starred, or a tag, chosen in the sidebar. */
export type Collection = { kind: "starred" } | { kind: "tag"; tag: string };

/** The chips that narrow the list to `collection`'s sessions. */
export function collectionChips(collection: Collection | null): FilterChip[] {
  if (!collection) return [];
  return collection.kind === "starred"
    ? [{ kind: "is", value: "starred" }]
    : [{ kind: "tag", value: collection.tag }];
}
