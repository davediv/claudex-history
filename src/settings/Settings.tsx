import {
  type KeyboardEvent as ReactKeyboardEvent,
  useId,
  useRef,
  useState,
} from "react";

import { type Backend, useBackend, useCommand } from "../bridge";
import type { TerminalChoice } from "../bridge/generated/TerminalChoice";
import type { Theme } from "../bridge/generated/Theme";
import { useIndexRunning } from "../shell/useIndexStatus";
import { Button, IconButton } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { CloseIcon } from "../ui/icons";
import { useModal } from "../ui/modal";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Switch";
import { useAction } from "../ui/useAction";
import { hotkeyFromEvent, hotkeyLabel } from "../panel/hotkey";
import { ArchiveSection } from "./ArchiveSection";
import { FoldersSection } from "./FoldersSection";
import { SettingRow, SettingsSection } from "./parts";
import { PrivacySection } from "./PrivacySection";
import { UpdatesSection } from "./UpdatesSection";
import { useSettings } from "./useSettings";
import "./settings.css";

const THEMES: readonly { value: Theme; label: string }[] = [
  { value: "dark", label: "Dark" },
  { value: "light", label: "Light" },
  { value: "system", label: "Match system" },
];

/** The theme: dark, light or following macOS (D-62, D-109). */
function AppearanceSection() {
  const { settings, update } = useSettings();
  const { problem, run } = useAction();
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
          onChange={(theme) => run(update({ theme }))}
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

/** Whether the app opens at login (D-40). */
function GeneralSection() {
  const { settings, update } = useSettings();
  const { problem, run } = useAction();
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
          onChange={(launchAtLogin) => run(update({ launchAtLogin }))}
        />
      </SettingRow>
      {problem && (
        <NoticeBanner tone="error" title="Launch at login could not be changed">
          {problem}
        </NoticeBanner>
      )}
      <HotkeyRow />
      <TerminalRow />
    </SettingsSection>
  );
}

const terminals = (backend: Backend) => backend.terminals();

/** Terminal, which macOS always has. */
const TERMINAL: TerminalChoice = {
  terminal: "terminal",
  name: "Terminal",
  installed: true,
};

/**
 * The terminal Resume opens (D-82): Terminal, and those of iTerm2, Ghostty
 * and Warp that are installed, by the names the core gives them. One chosen
 * and since removed stays listed, marked as not installed, so the choice
 * still shows.
 */
function TerminalRow() {
  const { settings, update } = useSettings();
  const { problem, run } = useAction();
  const found = useCommand(terminals);
  // Until the core answers, or if it cannot, Terminal is there anyway.
  const known = found.status === "ready" ? found.data : [TERMINAL];

  const chosen = settings?.terminal ?? "terminal";
  const offered = known
    .filter((choice) => choice.installed || choice.terminal === chosen)
    .map((choice) => ({
      value: choice.terminal,
      label: choice.installed ? choice.name : `${choice.name} (not installed)`,
    }));
  if (!offered.some((choice) => choice.value === chosen)) {
    // Until the core names it, it shows as settings store it.
    offered.push({ value: chosen, label: chosen });
  }
  return (
    <>
      <SettingRow
        label="Terminal"
        description="Resume opens a new window of this terminal in the session's folder and runs the resume command there."
      >
        <Segmented
          label="Terminal"
          options={offered}
          value={chosen}
          onChange={(terminal) => run(update({ terminal }))}
        />
      </SettingRow>
      {problem && (
        <NoticeBanner tone="error" title="The terminal could not be saved">
          {problem}
        </NoticeBanner>
      )}
    </>
  );
}

/**
 * The quick-search hotkey (US-18): shown as macOS writes it, recorded from
 * the next shortcut pressed, or cleared. One the core cannot register is
 * reported, and the previous one is kept.
 */
function HotkeyRow() {
  const { settings, update } = useSettings();
  const [recording, setRecording] = useState(false);
  const { problem, setProblem, run } = useAction();
  const hotkey = settings?.quickSearchHotkey ?? null;

  function save(value: string | null) {
    void run(update({ quickSearchHotkey: value }));
  }

  function onRecordKey(event: ReactKeyboardEvent<HTMLButtonElement>) {
    if (event.key === "Tab") return;
    event.preventDefault();
    event.stopPropagation();
    const plain =
      !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey;
    if (event.key === "Escape" && plain) {
      setRecording(false);
      return;
    }
    const pressed = hotkeyFromEvent(event.nativeEvent);
    if (!pressed) return;
    setRecording(false);
    save(pressed);
  }

  return (
    <>
      <SettingRow
        label="Quick search hotkey"
        description="Opens the quick-search panel over any app. Clicking the menu bar icon opens it too."
      >
        <div className="hotkey">
          {recording ? (
            <button
              type="button"
              className="hotkey__keys hotkey__keys--recording"
              autoFocus
              onKeyDown={onRecordKey}
              onBlur={() => setRecording(false)}
            >
              Press a shortcut…
            </button>
          ) : (
            <kbd className="hotkey__keys" aria-label="Current hotkey">
              {hotkey ? hotkeyLabel(hotkey) : "None"}
            </kbd>
          )}
          <Button
            disabled={!settings || recording}
            onClick={() => {
              setProblem(null);
              setRecording(true);
            }}
          >
            {hotkey ? "Change…" : "Set…"}
          </Button>
          {hotkey && (
            <Button disabled={!settings} onClick={() => save(null)}>
              Clear
            </Button>
          )}
        </div>
      </SettingRow>
      {problem && (
        <NoticeBanner tone="error" title="The hotkey could not be changed">
          {problem}
        </NoticeBanner>
      )}
    </>
  );
}

/** Pausing indexing, and rebuilding the index (D-93, D-94). */
function IndexingSection() {
  const { settings, update } = useSettings();
  const { problem, run } = useAction();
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
          onChange={(indexingPaused) => run(update({ indexingPaused }))}
        />
      </SettingRow>
      <RebuildRow />
      {problem && (
        <NoticeBanner
          tone="error"
          title="Indexing could not be paused or resumed"
        >
          {problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}

/** Rebuilds the index, and says so while it runs (D-93). */
function RebuildRow() {
  const backend = useBackend();
  const running = useIndexRunning();
  const [asked, setAsked] = useState(false);
  const { problem, run } = useAction();
  return (
    <>
      <SettingRow
        label="Rebuild index"
        description="Reads every session again, from its store or its archive copy. The library stays usable meanwhile, and your settings, stars and tags are kept."
      >
        <Button
          disabled={asked && running}
          onClick={() => {
            setAsked(true);
            void run(backend.rebuildIndex());
          }}
        >
          {asked && running ? "Rebuilding…" : "Rebuild index"}
        </Button>
      </SettingRow>
      {problem && (
        <NoticeBanner tone="error" title="The index could not be rebuilt">
          {problem}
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
      className="modal-backdrop modal-backdrop--settings"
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
          <UpdatesSection />
        </div>
      </div>
    </div>
  );
}
