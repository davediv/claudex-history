import type { SessionState } from "../bridge/generated/SessionState";

/**
 * Marks a session whose original file the vendor deleted: it is still read
 * in full, from the index and the archive (D-22). Nothing for any other.
 */
export function SourceDeletedMark({ state }: { state: SessionState }) {
  if (state !== "sourceDeleted") return null;
  return (
    <span
      className="state-mark"
      title="Its original file is gone. Claudex History keeps it from the archive."
    >
      Source deleted
    </span>
  );
}
