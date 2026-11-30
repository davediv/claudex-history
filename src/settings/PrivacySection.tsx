import { useCallback, useEffect, useState } from "react";

import { sessionKey, useBackend } from "../bridge";
import type { RemovedSession } from "../bridge/generated/RemovedSession";
import { useIndexStatus } from "../shell/useIndexStatus";
import { Button } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { SourceBadge } from "../ui/SourceBadge";
import { formatFull } from "../ui/time";
import { SettingsSection } from "./parts";

/** One removed session: what it was, when, and whether it can come back. */
function RemovedLine({
  session,
  onRestore,
}: {
  session: RemovedSession;
  onRestore: () => void;
}) {
  const title = session.title ?? "Untitled session";
  return (
    <li className="settings__folder">
      <SourceBadge source={session.source} />
      <span className="settings__folder-path" title={title}>
        {title}
      </span>
      {session.lastActive && (
        <time className="meta" dateTime={session.lastActive}>
          {formatFull(session.lastActive)}
        </time>
      )}
      {session.restorable ? (
        <Button
          variant="ghost"
          aria-label={`Restore ${title}`}
          onClick={onRestore}
        >
          Restore
        </Button>
      ) : (
        <span className="settings__folder-state">
          Cannot be restored: its source file is gone
        </span>
      )}
    </li>
  );
}

/**
 * What the person took out of the app (US-40, D-108): removed sessions, each
 * restored from its source file while that is there.
 */
export function PrivacySection() {
  const backend = useBackend();
  const status = useIndexStatus();
  const [removed, setRemoved] = useState<RemovedSession[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(() => {
    backend
      .removedSessions()
      .then(setRemoved, (error: Error) => setProblem(error.message));
  }, [backend]);
  // Listed again as each run ends, and once a session comes back.
  const revision = status ? `${status.running}:${status.written}` : "";
  useEffect(load, [load, revision]);

  return (
    <SettingsSection title="Privacy">
      <div className="settings__row settings__row--stacked">
        <div className="settings__row-label">Removed sessions</div>
        <p className="settings__row-description">
          Sessions you removed are not indexed or archived again. Restoring one
          reads it again from its source file.
        </p>
        {removed && removed.length > 0 ? (
          <ul className="settings__folders" aria-label="Removed sessions">
            {removed.map((session) => (
              <RemovedLine
                key={sessionKey(session)}
                session={session}
                onRestore={() => {
                  setProblem(null);
                  backend
                    .restoreSession(session.source, session.id)
                    .then(load, (error: Error) => setProblem(error.message));
                }}
              />
            ))}
          </ul>
        ) : (
          <p className="settings__row-description">
            {removed ? "No session has been removed." : "Loading…"}
          </p>
        )}
      </div>
      {problem && (
        <NoticeBanner tone="error" title="The session could not be restored">
          {problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}
