import { useId, useRef, useState } from "react";

import { useBackend } from "../bridge";
import type { Theme } from "../bridge/generated/Theme";
import { useIndexStatus } from "../shell/useIndexStatus";
import { Button, IconButton } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { CloseIcon } from "../ui/icons";
import { useModal } from "../ui/modal";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Switch";
import { ArchiveSection } from "./ArchiveSection";
import { FoldersSection } from "./FoldersSection";
import { SettingRow, SettingsSection } from "./parts";
import { PrivacySection } from "./PrivacySection";
import { useSettings } from "./useSettings";
import "./settings.css";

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

function GeneralSection() {
  const { settings, update } = useSettings();
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <SettingsSection title="General">
      <SettingRow
        label="Launch at login"
        description="Opens Claudex History in the menu bar when you log in, so it keeps indexing. Closing its window always leaves it there."
      >
        <Switch
          label="Open at login"
          checked={settings?.launchAtLogin ?? false}
          disabled={!settings}
          onChange={(launchAtLogin) => {
            setProblem(null);
            update({ launchAtLogin }).catch((error: Error) =>
              setProblem(error.message),
            );
          }}
        />
      </SettingRow>
      {problem && (
        <NoticeBanner tone="error" title="Launch at login could not be changed">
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

/**
 * The settings screen (US-43), over the main window: each feature adds its
 * section here. Esc closes it and focus goes back to where it was.
 */
export function SettingsDialog({ onClose }: { onClose: () => void }) {
  const dialog = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const onKeyDown = useModal(dialog, onClose);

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
          <GeneralSection />
          <FoldersSection />
          <IndexingSection />
          <ArchiveSection />
          <PrivacySection />
        </div>
      </div>
    </div>
  );
}
