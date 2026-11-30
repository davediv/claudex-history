import { type Backend, useFollowed } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";

const askStatus = (backend: Backend) => backend.indexStatus();

/**
 * Where indexing stands, followed as it moves. Without a status the
 * indicator stays hidden; the lists still work.
 */
export function useIndexStatus(): IndexStatus | null {
  return useFollowed("indexStatus", askStatus)[0];
}

const isRunning = (status: IndexStatus) => status.running;

/**
 * Whether indexing is running, followed as it moves. A component that needs
 * only this re-renders when it flips, not on every status the core sends.
 */
export function useIndexRunning(): boolean {
  return useFollowed("indexStatus", askStatus, isRunning)[0] ?? false;
}

/**
 * What changes when the sessions listed may have, so a list can fetch
 * again: how many files a run has read, whether it is still going, and each
 * command that changed them, such as a removal, paused or not. A run that
 * finds nothing new changes it only as it starts and ends.
 */
export function indexRevision(status: IndexStatus | null): string {
  if (!status) return "";
  return `${status.running}:${status.written}:${status.revision}`;
}

/** What changes once an indexing run ends, for views that refresh then. */
export function runRevision(status: IndexStatus | null): string {
  if (!status) return "";
  const written = status.running ? 0 : status.written;
  return `${status.running}:${written}:${status.revision}`;
}
