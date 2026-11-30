import { useCallback, useEffect, useRef, useState } from "react";

import { type Backend, useBackend, useCommand } from "../bridge";
import type { Storage } from "../bridge/generated/Storage";
import { Button } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { formatBytes } from "../ui/bytes";
import { plural } from "../ui/plural";
import { knownSource } from "../ui/sources";
import { Switch } from "../ui/Switch";
import { SettingRow, SettingsSection } from "./parts";
import { useSettings } from "./useSettings";

const vendorRetention = (backend: Backend) => backend.vendorRetention();

/** What the section is asking the person, if anything. */
type Question = "turnOff" | "purge" | null;

/** The space the archive and the index take, in a line. */
function describeStorage(storage: Storage): string {
  const archive = storage.archive.map(
    ({ source, bytes }) =>
      `${knownSource(source)?.name ?? source} archive ${formatBytes(bytes)}`,
  );
  if (archive.length === 0) archive.push("Archive empty");
  return [...archive, `Index ${formatBytes(storage.index)}`].join(" · ");
}

/**
 * Turning a question's panel on moves focus into it, so its choices are
 * the next thing read and reached.
 */
function useFocusOnOpen(open: boolean) {
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (open) panel.current?.querySelector<HTMLElement>("button")?.focus();
  }, [open]);
  return panel;
}

/**
 * The archive (US-23, US-24): the space it and the index take, turning it
 * off with a choice to keep or purge the copies, purging it, and how long
 * Claude Code keeps sessions, which the app only reads (D-56, D-86).
 */
export function ArchiveSection() {
  const backend = useBackend();
  const { settings, update } = useSettings();
  const retention = useCommand(vendorRetention);
  const [storage, setStorage] = useState<Storage | null>(null);
  const [question, setQuestion] = useState<Question>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const panel = useFocusOnOpen(question !== null);

  const measure = useCallback(() => {
    backend
      .storage()
      .then(setStorage, (error: Error) => setProblem(error.message));
  }, [backend]);
  useEffect(measure, [measure]);

  const enabled = settings?.archiveEnabled ?? true;

  /** Runs `act`, then measures again; a failure is shown. */
  function perform(act: () => Promise<unknown>) {
    setBusy(true);
    setProblem(null);
    act()
      .then(() => setQuestion(null))
      .catch((error: Error) => setProblem(error.message))
      .finally(() => {
        setBusy(false);
        measure();
      });
  }

  const purge = () =>
    perform(() => backend.purgeArchive().then((after) => setStorage(after)));

  const leaving = storage?.sourceDeleted ?? 0;
  const consequence =
    leaving > 0
      ? `${plural(leaving, "session")} whose source was deleted will leave the library.`
      : "No session depends on the archive alone.";

  return (
    <SettingsSection title="Archive">
      <SettingRow
        label="Archive sessions"
        description="Keeps a compressed copy of every session, so it stays readable after Claude Code or Codex deletes it."
      >
        <Switch
          label="On"
          checked={enabled}
          disabled={!settings || busy}
          onChange={(on) => {
            if (on) {
              setQuestion(null);
              perform(() => update({ archiveEnabled: true }));
            } else {
              setQuestion("turnOff");
            }
          }}
        />
      </SettingRow>
      {question === "turnOff" && (
        <div
          ref={panel}
          className="settings__question"
          role="group"
          aria-label="Turn the archive off"
        >
          <p className="settings__question-text">
            Turn the archive off? No new copies will be made, and a session will
            leave the library when its source is deleted. Keep the copies
            already made, or purge them? {consequence}
          </p>
          <div className="settings__question-actions">
            <Button
              disabled={busy}
              onClick={() => perform(() => update({ archiveEnabled: false }))}
            >
              Keep copies
            </Button>
            <Button variant="danger" disabled={busy} onClick={purge}>
              Purge copies
            </Button>
            <Button variant="ghost" onClick={() => setQuestion(null)}>
              Cancel
            </Button>
          </div>
        </div>
      )}

      <SettingRow
        label="Space used"
        description={
          <span className="meta">
            {storage ? describeStorage(storage) : "Measuring…"}
          </span>
        }
      >
        <Button
          variant="danger"
          disabled={busy || !storage || storage.archive.length === 0}
          onClick={() => setQuestion("purge")}
        >
          Purge archive…
        </Button>
      </SettingRow>
      {question === "purge" && (
        <div
          ref={panel}
          className="settings__question"
          role="group"
          aria-label="Purge the archive"
        >
          <p className="settings__question-text">
            Purge the archive? Every copy is deleted and the archive is turned
            off. {consequence}
          </p>
          <div className="settings__question-actions">
            <Button variant="danger" disabled={busy} onClick={purge}>
              Purge
            </Button>
            <Button variant="ghost" onClick={() => setQuestion(null)}>
              Cancel
            </Button>
          </div>
        </div>
      )}

      {retention.status === "ready" && (
        <SettingRow
          label={`Claude Code keeps sessions for ${plural(retention.data.days, "day")}`}
          description={
            <>
              It deletes older sessions on its own; the archive keeps them.{" "}
              {retention.data.set
                ? `Set by ${retention.data.setting} in ${retention.data.settingsFile}.`
                : `Its default, as ${retention.data.settingsFile} does not set ${retention.data.setting}.`}{" "}
              Claude Code's advice: raise {retention.data.setting} in that file
              to keep sessions longer. Claudex History never changes it.
            </>
          }
        >
          <Button
            onClick={() => {
              navigator.clipboard
                .writeText(retention.data.setting)
                .then(() => setCopied(true))
                .catch(() => setCopied(false));
            }}
          >
            {copied ? "Copied" : "Copy setting name"}
          </Button>
        </SettingRow>
      )}
      {problem && (
        <NoticeBanner tone="error" title="The archive could not be changed">
          {problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}
