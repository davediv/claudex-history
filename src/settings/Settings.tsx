import { useId, useRef, useState } from "react";

import { type Backend, useBackend, useCommand } from "../bridge";
import type { TerminalChoice } from "../bridge/generated/TerminalChoice";
import type { Theme } from "../bridge/generated/Theme";
import { useIndexRunning } from "../shell/useIndexStatus";
import { Keys } from "../shortcuts/Keys";
import { ariaKeys, SHORTCUTS } from "../shortcuts/registry";
import { Button, IconButton } from "../ui/Button";
import { Problem } from "../ui/Feedback";
import { CloseIcon } from "../ui/icons";
import { useModal } from "../ui/modal";
import { Segmented } from "../ui/Segmented";
import { useAction } from "../ui/useAction";
import { ArchiveSection } from "./ArchiveSection";
import { DiagnosticsSection } from "./DiagnosticsSection";
import { FoldersSection } from "./FoldersSection";
import { HotkeySetting } from "./HotkeySetting";
import { SettingRow, SettingsSection, SettingSwitch } from "./parts";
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
      <Problem title="The theme could not be saved" problem={problem} />
    </SettingsSection>
  );
}

/**
 * Whether the app opens at login (D-40), the hotkey, the terminal for
 * Resume, and the way to the shortcut sheet (D-88).
 */
function GeneralSection({ onShowShortcuts }: { onShowShortcuts: () => void }) {
  return (
    <SettingsSection title="General">
      <SettingSwitch
        label="Launch at login"
        description="Opens Claudex History in the menu bar when you log in, so it keeps indexing. Closing its window always leaves it there."
        switchLabel="Open at login"
        setting="launchAtLogin"
      />
      <HotkeySetting description="Opens the quick-search panel over any app. Clicking the menu bar icon opens it too." />
      <TerminalRow />
      <SettingRow
        label="Keyboard shortcuts"
        description={
          <>
            Every shortcut, by where it works.{" "}
            <Keys keys={SHORTCUTS.shortcuts.keys[0]} /> shows them anywhere in
            the window.
          </>
        }
      >
        {/* Settings keeps every key to itself, so the shortcut that opens
            the sheet does not work from here, and the button names none. */}
        <Button onClick={onShowShortcuts}>Show shortcuts</Button>
      </SettingRow>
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
      <Problem title="The terminal could not be saved" problem={problem} />
    </>
  );
}

/** Pausing indexing, and rebuilding the index (D-93, D-94). */
function IndexingSection() {
  return (
    <SettingsSection title="Indexing">
      <SettingSwitch
        label="Pause indexing"
        description="Stops reading new and changed sessions until you resume, even after a relaunch. The library stays as it is."
        switchLabel="Paused"
        setting="indexingPaused"
      />
      <RebuildRow />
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
          busy={asked && running}
          onClick={() => {
            setAsked(true);
            void run(backend.rebuildIndex());
          }}
        >
          {asked && running ? "Rebuilding…" : "Rebuild index"}
        </Button>
      </SettingRow>
      <Problem title="The index could not be rebuilt" problem={problem} />
    </>
  );
}

/**
 * The settings screen (US-43), over the main window: theme; login, hotkey,
 * terminal and the way to the shortcut sheet; stores and extra folders;
 * pausing and rebuilding the index; the archive; excluded projects and
 * removed sessions; updates; and copying diagnostics. The registry's
 * `close` shortcut closes it, and focus goes back to where it was.
 */
export function SettingsDialog({
  onClose,
  onShowShortcuts,
}: {
  onClose: () => void;
  /** Closes settings and opens the shortcut sheet. */
  onShowShortcuts: () => void;
}) {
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
            aria-keyshortcuts={ariaKeys("close")}
            onClick={onClose}
          />
        </header>
        <div className="settings__body">
          <AppearanceSection />
          <GeneralSection onShowShortcuts={onShowShortcuts} />
          <FoldersSection />
          <IndexingSection />
          <ArchiveSection />
          <PrivacySection />
          <UpdatesSection />
          <DiagnosticsSection />
        </div>
      </div>
    </div>
  );
}
