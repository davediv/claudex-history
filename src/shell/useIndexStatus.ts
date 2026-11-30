import { useEffect, useState } from "react";

import { useBackend } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";

/**
 * Where indexing stands, followed as it moves. It subscribes before asking,
 * so no change is missed, and an event that arrives first wins over the
 * answer to the question.
 */
export function useIndexStatus(): IndexStatus | null {
  const backend = useBackend();
  const [status, setStatus] = useState<IndexStatus | null>(null);
  useEffect(() => {
    let live = true;
    let heard = false;
    let unlisten: (() => void) | undefined;
    backend
      .listen("indexStatus", (next) => {
        heard = true;
        if (live) setStatus(next);
      })
      .then((stop) => {
        if (!live) return stop();
        unlisten = stop;
        return backend.indexStatus().then((current) => {
          if (live && !heard) setStatus(current);
        });
      })
      // Without a status the indicator stays hidden; the list still works.
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, [backend]);
  return status;
}

/**
 * What changes when indexing has written sessions, so a list can fetch
 * again: how many files the run has read, and whether it is still going. A
 * run that finds nothing new changes it only as it starts and ends.
 */
export function indexRevision(status: IndexStatus | null): string {
  if (!status) return "";
  return `${status.running}:${status.written}`;
}

/** What changes once an indexing run ends, for views that refresh then. */
export function runRevision(status: IndexStatus | null): string {
  if (!status) return "";
  return `${status.running}:${status.running ? 0 : status.written}`;
}
