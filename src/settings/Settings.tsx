import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";

import { useBackend } from "../bridge";
import type { Theme } from "../bridge/generated/Theme";
import { useIndexStatus } from "../shell/useIndexStatus";
import { Button, IconButton } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { CloseIcon } from "../ui/icons";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Switch";
import { useSettings } from "./useSettings";
import "./settings.css";

type SectionProps = { title: string; children: ReactNode };

/** One section of the settings screen, under its heading. */
export function SettingsSection({ title, children }: SectionProps) {
  const id = useId();
  return (
    <section className="settings__section" aria-labelledby={id}>
      <h3 id={id} className="settings__section-title">
        {title}
      </h3>
      {children}
    </section>
  );
}

type RowProps = {
  label: string;
  description?: ReactNode;
  children: ReactNode;
};

/** One setting: what it is, what it does, and its control. */
export function SettingRow({ label, description, children }: RowProps) {
  return (
    <div className="settings__row">
      <div className="settings__row-text">
        <div className="settings__row-label">{label}</div>
        {description && (
          <div className="settings__row-description">{description}</div>
        )}
      </div>
      <div className="settings__row-control">{children}</div>
    </div>
  );
}

const THEMES: readonly { value: Theme; label: string }[] = [
  { value: "dark", label: "Dark" },
  { value: "light", label: "Light" },
  { value: "system", label: "Match system" },
];

function AppearanceSection() {
  const { settings, update } = useSettings();
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <SettingsSection title="Appearance">
      <SettingRow
        label="Theme"
        description="Match system follows macOS's appearance as it changes."
      >
        <Segmented
          label="Theme"
          options={THEMES}
          value={settings?.theme ?? "dark"}
          onChange={(theme) => {
            setProblem(null);
            update({ theme }).catch((error: Error) =>
              setProblem(error.message),
            );
          }}
        />
      </SettingRow>
      {problem && (
        <NoticeBanner tone="error" title="The theme could not be saved">
          {problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}

function IndexingSection() {
  const { settings, update } = useSettings();
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <SettingsSection title="Indexing">
      <SettingRow
        label="Pause indexing"
        description="Stops reading new and changed sessions until you resume, even after a relaunch. The library stays as it is."
      >
        <Switch
          label="Paused"
          checked={settings?.indexingPaused ?? false}
          disabled={!settings}
          onChange={(indexingPaused) => {
            setProblem(null);
            update({ indexingPaused }).catch((error: Error) =>
              setProblem(error.message),
            );
          }}
        />
      </SettingRow>
      <RebuildRow />
      {problem && (
        <NoticeBanner tone="error" title="Indexing could not be paused">
          {problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}

/** Rebuilds the index, and says so while it runs (D-93). */
function RebuildRow() {
  const backend = useBackend();
  const status = useIndexStatus();
  const [state, setState] = useState<
    { step: "idle" | "asked" } | { step: "failed"; message: string }
  >({ step: "idle" });
  const running = status?.running ?? false;
  return (
    <>
      <SettingRow
        label="Rebuild index"
        description="Reads every session again, from its store or its archive copy. The library stays usable meanwhile, and your settings, stars and tags are kept."
      >
        <Button
          disabled={state.step === "asked" && running}
          onClick={() => {
            setState({ step: "asked" });
            backend
              .rebuildIndex()
              .catch((error: Error) =>
                setState({ step: "failed", message: error.message }),
              );
          }}
        >
          {state.step === "asked" && running ? "Rebuilding…" : "Rebuild index"}
        </Button>
      </SettingRow>
      {state.step === "failed" && (
        <NoticeBanner tone="error" title="The index could not be rebuilt">
          {state.message}
        </NoticeBanner>
      )}
    </>
  );
}

/** Every element in `root` that Tab can reach, in order. */
function tabbable(root: HTMLElement): HTMLElement[] {
  return [
    ...root.querySelectorAll<HTMLElement>(
      'button, input, select, textarea, a[href], [tabindex]:not([tabindex="-1"])',
    ),
  ].filter(
    (element) =>
      element.tabIndex >= 0 && !element.matches(":disabled, [hidden] *"),
  );
}

/**
 * The settings screen (US-43), over the main window: each feature adds its
 * section here. Esc closes it and focus goes back to where it was.
 */
export function SettingsDialog({ onClose }: { onClose: () => void }) {
  const dialog = useRef<HTMLDivElement>(null);
  const titleId = useId();

  useEffect(() => {
    const returnTo = document.activeElement;
    const root = dialog.current;
    if (root) (tabbable(root)[0] ?? root).focus();
    return () => {
      if (returnTo instanceof HTMLElement && returnTo.isConnected) {
        returnTo.focus();
      }
    };
  }, []);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    // Nothing behind a modal screen hears its keys.
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
      return;
    }
    const root = dialog.current;
    if (event.key !== "Tab" || !root) return;
    // Tab and Shift+Tab stay within the screen.
    const stops = tabbable(root);
    const first = stops[0];
    const last = stops[stops.length - 1];
    if (!first || !last) return;
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  return (
    <div
      className="settings-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialog}
        className="settings"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onKeyDown={onKeyDown}
      >
        <header className="settings__header">
          <h2 id={titleId} className="settings__title">
            Settings
          </h2>
          <IconButton
            label="Close settings"
            icon={<CloseIcon />}
            aria-keyshortcuts="Escape"
            onClick={onClose}
          />
        </header>
        <div className="settings__body">
          <AppearanceSection />
          <IndexingSection />
        </div>
      </div>
    </div>
  );
}
