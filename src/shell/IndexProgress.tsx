import { useEffect, useState } from "react";

import { useBackend } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import { Button } from "../ui/Button";
import { Announcement, Problem, ProgressIndicator } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { fractionDone } from "../ui/progress";
import { useAction } from "../ui/useAction";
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

/** What indexing is doing, as its line shows it and as it is read out. */
type RunState = {
  /** Stopped by a problem, paused, running, or done with what it found. */
  kind: "stopped" | "paused" | "running" | "done";
  /** What a live region reads out (D-90). */
  spoken: string;
  /** What the line shows. */
  seen: string;
};

/**
 * What indexing is doing: stopped by a problem, paused, finding or indexing
 * sessions, or what the last run found; null when there is nothing to say.
 * A run is read out by quarters, so a long one is not read out at every
 * session, and seen session by session.
 */
function runState(status: IndexStatus, showRun: boolean): RunState | null {
  if (status.problem) {
    return { kind: "stopped", spoken: "", seen: status.problem };
  }
  if (status.paused) {
    const paused = "Indexing paused";
    return { kind: "paused", spoken: paused, seen: paused };
  }
  if (showRun) {
    const progress = status.progress;
    if (!progress) {
      const finding = "Finding sessions…";
      return { kind: "running", spoken: finding, seen: finding };
    }
    const quarters = Math.floor((fractionDone(progress) ?? 0) * 4);
    return {
      kind: "running",
      spoken:
        quarters > 0
          ? `Indexing sessions… ${quarters * 25}% done`
          : "Indexing sessions…",
      seen: progress.total
        ? `Indexing sessions… ${progress.done} of ${progress.total}`
        : "Indexing sessions…",
    };
  }
  const summary = summarise(status);
  return summary ? { kind: "done", spoken: summary, seen: summary } : null;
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
  const state = runState(status, showRun);
  return (
    <>
      <Announcement text={state?.spoken ?? ""} />
      {state && <IndexLine state={state} status={status} />}
    </>
  );
}

/** The run's line, as it is seen. */
function IndexLine({
  state,
  status,
}: {
  state: RunState;
  status: IndexStatus;
}) {
  switch (state.kind) {
    case "stopped":
      return (
        <div className="index-progress">
          <Problem title="Indexing stopped" problem={state.seen} />
        </div>
      );
    case "paused":
      return <PausedLine text={state.seen} />;
    case "running":
      return (
        <div className="index-progress">
          <ProgressIndicator
            label={state.seen}
            value={fractionDone(status.progress)}
          />
        </div>
      );
    case "done":
      return (
        <p className="index-progress index-progress--done">{state.seen}</p>
      );
  }
}

/** That indexing is paused, and the button that resumes it (D-94). */
function PausedLine({ text }: { text: string }) {
  const backend = useBackend();
  // A failure leaves it paused, which the line goes on saying.
  const resume = useAction();
  return (
    <div className="index-progress index-progress--paused">
      <p className="index-progress__line">{text}</p>
      <Button
        variant="ghost"
        busy={resume.busy}
        onClick={() =>
          void resume.run(backend.updateSettings({ indexingPaused: false }))
        }
      >
        Resume
      </Button>
    </div>
  );
}
