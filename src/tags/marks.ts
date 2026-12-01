// When the person's stars or tags change (US-33, US-34): the list and the
// sidebar read again, without waiting for indexing to move on.

import { useSyncExternalStore } from "react";

let revision = 0;
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Says a star or a tag changed, so the views that show them read again. */
export function marksChanged(): void {
  revision += 1;
  for (const listener of listeners) listener();
}

/** Changes each time a star or a tag does: a refresh key for views. */
export function useMarksRevision(): number {
  return useSyncExternalStore(subscribe, () => revision);
}
