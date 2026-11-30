import type { IndexStatus } from "../bridge/generated/IndexStatus";
import { NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { useIndexStatus } from "./useIndexStatus";

function sessions(count: number): string {
  return `${count} ${count === 1 ? "session" : "sessions"}`;
}

/** What the last finished run did, in a line. */
function summarise({ lastRun }: IndexStatus): string | null {
  if (!lastRun) return null;
  const parts = [
    lastRun.read + lastRun.resumed === 0
      ? `Up to date · ${sessions(lastRun.sessions)}`
      : `Indexed ${sessions(lastRun.sessions)}`,
  ];
  if (lastRun.failed > 0) parts.push(`${lastRun.failed} could not be read`);
  return parts.join(" · ");
}

/**
 * How far indexing has got while it runs, then what it found (US-01): the
 * library is usable all the while.
 */
export function IndexProgress() {
  const status = useIndexStatus();
  if (!status) return null;
  if (status.problem) {
    return (
      <div className="index-progress">
        <NoticeBanner tone="error" title="Indexing stopped">
          {status.problem}
        </NoticeBanner>
      </div>
    );
  }
  if (status.running) {
    const progress = status.progress;
    const total = progress?.total ?? null;
    return (
      <div className="index-progress">
        <ProgressIndicator
          label={
            progress && total !== null
              ? `Indexing sessions… ${progress.done} of ${total}`
              : "Finding sessions…"
          }
          value={progress && total ? progress.done / total : undefined}
        />
      </div>
    );
  }
  const summary = summarise(status);
  if (!summary) return null;
  return (
    <p className="index-progress index-progress--done" role="status">
      {summary}
    </p>
  );
}
