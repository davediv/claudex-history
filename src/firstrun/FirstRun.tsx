import { type ReactNode, useEffect, useId, useRef, useState } from "react";

import type { IndexStatus } from "../bridge/generated/IndexStatus";
import type { StoreReport } from "../bridge/generated/StoreReport";
import { HotkeySetting } from "../settings/HotkeySetting";
import { SettingSwitch } from "../settings/parts";
import { useAddFolder } from "../settings/useAddFolder";
import { useSettings } from "../settings/useSettings";
import { useIndexStatus } from "../shell/useIndexStatus";
import { ariaKeys } from "../shortcuts/registry";
import { Button } from "../ui/Button";
import { Problem, ProgressIndicator } from "../ui/Feedback";
import { useModal } from "../ui/modal";
import { plural } from "../ui/plural";
import { fractionDone } from "../ui/progress";
import { SourceBadge } from "../ui/SourceBadge";
import { useAction } from "../ui/useAction";
import "../settings/settings.css";
import "./firstrun.css";

/**
 * The first run, until it is finished, over the library it fills; once it
 * is, `children`, such as the update prompt, which waits until then
 * (US-41). Without settings, as when the library cannot be opened, there is
 * no first run to go through.
 */
export function FirstRunGate({ children }: { children?: ReactNode }) {
  const { settings } = useSettings();
  return settings?.firstRunDone === false ? <FirstRun /> : children;
}

/** The steps, each its title and body, in the PRD flow's order (§3.13). */
const STEPS = [
  { title: "Welcome to Claudex History", Body: FoundStep },
  { title: "What it keeps", Body: KeepsStep },
  { title: "How you open it", Body: OpensStep },
];

/**
 * Tells a new person what the app found and what it will do before it does
 * it (US-41, US-42, D-85): the stores and their session counts, the archive
 * and the update check with their switches, launch at login, and the
 * quick-search hotkey. Indexing is already running behind it, and finishing
 * shows the library, filling as it runs. Every step is reached and left by
 * keyboard: the registry's `nextControl` keys move, `press` presses, and
 * `close` goes back a step.
 */
function FirstRun() {
  const { update } = useSettings();
  const [step, setStep] = useState(0);
  const finish = useAction();
  const dialog = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const titleId = useId();
  const back = () => setStep((at) => Math.max(at - 1, 0));
  const onKeyDown = useModal(dialog, back, heading);
  const last = step === STEPS.length - 1;
  const { title, Body } = STEPS[step];

  // Each step is read from its heading, as the first one is.
  const shown = useRef(step);
  useEffect(() => {
    if (shown.current === step) return;
    shown.current = step;
    heading.current?.focus();
  }, [step]);

  return (
    <div className="modal-backdrop modal-backdrop--first-run">
      <div
        ref={dialog}
        className="first-run"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onKeyDown={onKeyDown}
      >
        <div className="first-run__header">
          <p className="first-run__step">
            Step {step + 1} of {STEPS.length}
          </p>
          <h2
            ref={heading}
            id={titleId}
            className="first-run__title"
            tabIndex={-1}
          >
            {title}
          </h2>
        </div>
        <div className="first-run__body">
          <Body />
        </div>
        <IndexingLine />
        <Problem
          title="The first run could not be saved"
          problem={finish.problem}
        />
        <div className="first-run__actions">
          {step > 0 && (
            <Button aria-keyshortcuts={ariaKeys("close")} onClick={back}>
              Back
            </Button>
          )}
          {last ? (
            <Button
              variant="primary"
              busy={finish.busy}
              onClick={() => void finish.run(update({ firstRunDone: true }))}
            >
              Open the library
            </Button>
          ) : (
            <Button variant="primary" onClick={() => setStep(step + 1)}>
              Continue
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * The stores in the sources' own folders, beside those of added folders, and
 * whether neither source was found in its own: then folders can be added,
 * one after another.
 */
function storesOf(status: IndexStatus | null) {
  const stores = status?.stores ?? [];
  const usual = stores.filter((store) => store.origin !== "extraFolder");
  return {
    looking: stores.length === 0,
    usual,
    added: stores.filter((store) => store.origin === "extraFolder"),
    none: usual.length > 0 && usual.every((store) => store.state !== "found"),
  };
}

/**
 * What the app found: each source's store with its session count, or that
 * it is not there, which is normal for a person who uses only one (US-42).
 * With neither found, it offers to add a folder that holds sessions.
 */
function FoundStep() {
  const status = useIndexStatus();
  const { looking, usual, added, none } = storesOf(status);
  const folder = useAddFolder();
  return (
    <>
      <p>
        Claudex History reads the sessions Claude Code and Codex already keep on
        this Mac, and brings them into one library you can search. It never
        changes their files.
      </p>
      {looking ? (
        <p role="status">Looking for Claude Code and Codex…</p>
      ) : (
        <ul className="first-run__stores" aria-label="What it found">
          {[...usual, ...added].map((store) => (
            <li
              key={`${store.source}:${store.path}`}
              className="first-run__store"
            >
              <SourceBadge source={store.source} />
              <StoreLine store={store} alone={none} />
            </li>
          ))}
        </ul>
      )}
      {none && (
        <div className="first-run__none">
          <p>
            Neither was found in its usual folder. If you keep sessions
            somewhere else, such as a backup or a moved folder, add it and it is
            read like a store.
          </p>
          <div>
            <Button
              variant={added.length > 0 ? "secondary" : "primary"}
              busy={folder.busy}
              onClick={() => void folder.add()}
            >
              {added.length > 0 ? "Add another folder…" : "Add a folder…"}
            </Button>
          </div>
          <Problem
            title="The folder could not be added"
            problem={folder.problem}
          />
        </div>
      )}
    </>
  );
}

/**
 * One store: found with its sessions and where, or not there, which is
 * normal for one of the two (US-42); `alone` when neither was found.
 */
function StoreLine({ store, alone }: { store: StoreReport; alone: boolean }) {
  if (store.state !== "found") {
    return (
      <span>
        <strong>{store.name}</strong>: not found
        {alone ? "." : ", which is fine if you don't use it."}
      </span>
    );
  }
  const added = store.origin === "extraFolder";
  return (
    <span>
      <strong>{added ? `${store.name} in ${store.path}` : store.name}</strong>:{" "}
      {plural(store.sessions, "session")}
      {store.problem ? (
        <span className="first-run__problem"> — {store.problem}</span>
      ) : (
        !added && <span className="meta"> · {store.path}</span>
      )}
    </span>
  );
}

/**
 * What the app keeps and asks for, each with its switch: the archive of
 * every session, and the update check, its only network request (D-22,
 * D-66).
 */
function KeepsStep() {
  return (
    <>
      <SettingSwitch
        label="The archive"
        description="It keeps a compressed copy of every session in its own folder, so a session stays readable after Claude Code or Codex deletes it. Turn it off, and see its size or purge it, in Settings."
        switchLabel="Archive sessions"
        setting="archiveEnabled"
      />
      <SettingSwitch
        label="The update check is its only network request"
        description="When it opens and once a day, it asks GitHub whether a newer version exists. Nothing about you or your sessions leaves this Mac."
        switchLabel="Check for updates"
        setting="updateCheck"
      />
    </>
  );
}

/**
 * How the person opens it: at login, off unless they choose it (D-40), and
 * the quick-search hotkey it proposes, which they can change or skip (D-85).
 */
function OpensStep() {
  return (
    <>
      <SettingSwitch
        label="Launch at login"
        description="Opens it in the menu bar when you log in, so the library stays current. Off unless you turn it on."
        switchLabel="Open at login"
        setting="launchAtLogin"
      />
      <HotkeySetting
        clearLabel="Skip"
        description="Opens the quick-search panel over any app. Change it, or skip it and click the menu bar icon instead."
      />
    </>
  );
}

/** That indexing is already under way behind the flow, and how far. */
function IndexingLine() {
  const status = useIndexStatus();
  const progress = status?.progress;
  if (!status?.running || !progress) return null;
  const label = progress.total
    ? `Indexing in the background: ${progress.done.toLocaleString("en-US")} of ${plural(progress.total, "session")}`
    : "Indexing in the background";
  return <ProgressIndicator label={label} value={fractionDone(progress)} />;
}
