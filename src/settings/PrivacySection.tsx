import { useCallback, useEffect, useState } from "react";

import { sessionKey, useBackend } from "../bridge";
import type { ExcludedProject } from "../bridge/generated/ExcludedProject";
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
 * restored from its source file while that is there, and excluded
 * projects, each included again.
 */
export function PrivacySection() {
  const backend = useBackend();
  const status = useIndexStatus();
  const [removed, setRemoved] = useState<RemovedSession[] | null>(null);
  const [excluded, setExcluded] = useState<ExcludedProject[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(() => {
    const failed = (error: Error) => setProblem(error.message);
    backend.removedSessions().then(setRemoved, failed);
    backend.excludedProjects().then(setExcluded, failed);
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
      <div className="settings__row settings__row--stacked">
        <div className="settings__row-label">Excluded projects</div>
        <p className="settings__row-description">
          No session from an excluded project is indexed or archived. Including
          one reads its sessions again from the source files that still exist.
        </p>
        {excluded && excluded.length > 0 ? (
          <ul className="settings__folders" aria-label="Excluded projects">
            {excluded.map((project) => (
              <li key={project.root} className="settings__folder">
                <span className="settings__folder-state">{project.name}</span>
                <span
                  className="settings__folder-path meta"
                  title={project.root}
                >
                  {project.root}
                </span>
                <Button
                  variant="ghost"
                  aria-label={`Include ${project.name}`}
                  onClick={() => {
                    setProblem(null);
                    backend
                      .includeProject(project.root)
                      .then(load, (error: Error) => setProblem(error.message));
                  }}
                >
                  Include
                </Button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="settings__row-description">
            {excluded ? "No project is excluded." : "Loading…"}
          </p>
        )}
      </div>
      {problem && (
        <NoticeBanner tone="error" title="This could not be changed">
          {problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}
