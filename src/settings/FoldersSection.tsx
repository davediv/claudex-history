import { useCallback, useEffect, useState } from "react";

import { useBackend } from "../bridge";
import type { FolderReport } from "../bridge/generated/FolderReport";
import type { StoreReport } from "../bridge/generated/StoreReport";
import { useIndexStatus } from "../shell/useIndexStatus";
import { Button } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { SourceBadge } from "../ui/SourceBadge";
import { SettingsSection } from "./parts";
import { useAddFolder } from "./useAddFolder";

/** A store found, in a line: its source, folder, state and sessions. */
function StoreLine({ store }: { store: StoreReport }) {
  return (
    <li className="settings__folder">
      <SourceBadge source={store.source} />
      <span className="settings__folder-path meta" title={store.path}>
        {store.path}
      </span>
      <span className="settings__folder-state">
        {store.state === "found"
          ? plural(store.sessions, "session")
          : "Not found"}
      </span>
    </li>
  );
}

/** What a folder the person added holds, in words. */
function describeFolder(folder: FolderReport, stores: StoreReport[]): string {
  if (folder.state === "missing") return "Not found";
  if (folder.sources.length === 0) {
    return "No Claude Code or Codex sessions found here";
  }
  const sessions = stores
    .filter((store) => store.path === folder.path)
    .reduce((sum, store) => sum + store.sessions, 0);
  return plural(sessions, "session");
}

/**
 * The stores the app found and the folders the person added (US-22, US-43):
 * a folder can be added with the folder picker and taken out again.
 */
export function FoldersSection() {
  const backend = useBackend();
  const status = useIndexStatus();
  const [folders, setFolders] = useState<FolderReport[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const adding = useAddFolder(setFolders);

  const load = useCallback(() => {
    backend
      .extraFolders()
      .then(setFolders, (error: Error) => setProblem(error.message));
  }, [backend]);
  // Listed again as indexing reports what each folder holds.
  const stores = status?.stores ?? [];
  const revision = stores
    .map((store) => `${store.path}:${store.sessions}`)
    .join("|");
  useEffect(load, [load, revision]);

  const found = stores.filter((store) => store.origin !== "extraFolder");
  const shownProblem = problem ?? adding.problem;
  return (
    <SettingsSection title="Folders">
      <div className="settings__row settings__row--stacked">
        <div className="settings__row-label">Stores found</div>
        {found.length > 0 ? (
          <ul className="settings__folders" aria-label="Stores found">
            {found.map((store) => (
              <StoreLine key={`${store.source}:${store.path}`} store={store} />
            ))}
          </ul>
        ) : (
          <p className="settings__row-description">Looking for stores…</p>
        )}
      </div>
      <div className="settings__row settings__row--stacked">
        <div className="settings__row-label">Extra folders</div>
        <p className="settings__row-description">
          A backup, a moved store or a folder of session files. Claudex History
          works out whose sessions it holds, skips those it already has, and
          watches it like a store. It never changes the files.
        </p>
        {folders && folders.length > 0 && (
          <ul className="settings__folders" aria-label="Extra folders">
            {folders.map((folder) => (
              <li key={folder.path} className="settings__folder">
                {folder.sources.map((source) => (
                  <SourceBadge key={source} source={source} />
                ))}
                <span
                  className="settings__folder-path meta"
                  title={folder.path}
                >
                  {folder.path}
                </span>
                <span className="settings__folder-state">
                  {describeFolder(folder, stores)}
                </span>
                <Button
                  variant="ghost"
                  aria-label={`Remove ${folder.path}`}
                  onClick={() => {
                    setProblem(null);
                    backend
                      .removeFolder(folder.path)
                      .then(setFolders, (error: Error) =>
                        setProblem(error.message),
                      );
                  }}
                >
                  Remove
                </Button>
              </li>
            ))}
          </ul>
        )}
        <div>
          <Button disabled={adding.busy} onClick={() => void adding.add()}>
            Add folder…
          </Button>
        </div>
      </div>
      {shownProblem && (
        <NoticeBanner tone="error" title="The folder could not be changed">
          {shownProblem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}
