import { useEffect, useState } from "react";

import { useBackend } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import { Button } from "../ui/Button";
import { Announcement, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { useIndexStatus } from "./useIndexStatus";

/**
 * How long a run that follows a finished one must go on before it is
 * shown: the runs that keep the library current while sessions are being
 * written take a moment, and would only flicker.
 */
export const QUIET_RUN_MS = 400;

/** What the last finished run did, in a line, with the stores missing. */
function summarise({ lastRun, stores }: IndexStatus): string | null {
  if (!lastRun) return null;
  const parts = [
    lastRun.read + lastRun.resumed === 0
      ? `Up to date · ${plural(lastRun.sessions, "session")}`
      : `Indexed ${plural(lastRun.sessions, "session")}`,
  ];
  if (lastRun.failed > 0) parts.push(`${lastRun.failed} could not be read`);
  // One source missing is normal (D-85), so it is said, not raised.
  for (const store of stores) {
    if (store.state === "missing") parts.push(`${store.name} not found`);
  }
  return parts.join(" · ");
}

/**
 * Whether a run is going on that is worth showing: the first one at once,
 * a later one once it has gone on for {@link QUIET_RUN_MS}.
 */
function useVisibleRun(status: IndexStatus | null): boolean {
  const running = status?.running ?? false;
  const quiet = running && status?.lastRun != null;
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!quiet) return;
    const timer = setTimeout(() => setShown(true), QUIET_RUN_MS);
    return () => {
      clearTimeout(timer);
      setShown(false);
    };
  }, [quiet]);
  return running && (!quiet || shown);
}

/**
 * What a run says through a live region (D-90): that it is finding or
 * indexing sessions, how far it has got by quarters, so a long run is not
 * read out at every session, then what it found, or that it is paused.
 */
function announcement(status: IndexStatus, showRun: boolean): string {
  if (status.problem) return "";
  if (status.paused) return "Indexing paused";
  if (showRun) {
    const progress = status.progress;
    if (!progress) return "Finding sessions…";
    const quarters = progress.total
      ? Math.floor((progress.done / progress.total) * 4)
      : 0;
    return quarters > 0
      ? `Indexing sessions… ${quarters * 25}% done`
      : "Indexing sessions…";
  }
  return summarise(status) ?? "";
}

/**
 * How far indexing has got while it runs, then what it found (US-01), or
 * that it is paused (D-94): the library is usable all the while. A screen
 * reader hears each change.
 */
export function IndexProgress() {
  const status = useIndexStatus();
  const showRun = useVisibleRun(status);
  if (!status) return null;
  return (
    <>
      <Announcement text={announcement(status, showRun)} />
      <IndexLine status={status} showRun={showRun} />
    </>
  );
}

/** The run's line, as it is seen. */
function IndexLine({
  status,
  showRun,
}: {
  status: IndexStatus;
  showRun: boolean;
}) {
  const backend = useBackend();
  const [resuming, setResuming] = useState(false);
  if (status.problem) {
    return (
      <div className="index-progress">
        <NoticeBanner tone="error" title="Indexing stopped">
          {status.problem}
        </NoticeBanner>
      </div>
    );
  }
  if (status.paused) {
    return (
      <div className="index-progress index-progress--paused">
        <p className="index-progress__line">Indexing paused</p>
        <Button
          variant="ghost"
          disabled={resuming}
          onClick={() => {
            setResuming(true);
            backend
              .updateSettings({ indexingPaused: false })
              .catch(() => undefined)
              .finally(() => setResuming(false));
          }}
        >
          Resume
        </Button>
      </div>
    );
  }
  if (showRun) {
    const progress = status.progress;
    return (
      <div className="index-progress">
        <ProgressIndicator
          label={
            progress
              ? `Indexing sessions… ${progress.done} of ${progress.total}`
              : "Finding sessions…"
          }
          value={progress?.total ? progress.done / progress.total : undefined}
        />
      </div>
    );
  }
  const summary = summarise(status);
  if (!summary) return null;
  return <p className="index-progress index-progress--done">{summary}</p>;
}
