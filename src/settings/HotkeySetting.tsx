import {
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";

import { type Backend, useCommand } from "../bridge";
import { hotkeyFromEvent } from "../panel/hotkey";
import { Keys } from "../shortcuts/Keys";
import { hotkeyKeys, isShortcut, NO_HOTKEY } from "../shortcuts/registry";
import { Button } from "../ui/Button";
import { NoticeBanner, Problem } from "../ui/Feedback";
import { useAction } from "../ui/useAction";
import { SettingRow } from "./parts";
import { useSettings } from "./useSettings";

const askHotkeyProblem = (backend: Backend) => backend.hotkeyProblem();

type HotkeySettingProps = {
  /** What the hotkey does, under its label. */
  description: ReactNode;
  /** The button that leaves the app without a hotkey: Clear, or Skip. */
  clearLabel?: string;
};

/**
 * The quick-search hotkey (US-18, D-85): shown as macOS writes it, recorded
 * from the next shortcut pressed, or cleared. One the core cannot register
 * is reported, and the previous one is kept; one that could not be
 * registered as the app started is reported until another is chosen.
 */
export function HotkeySetting({
  description,
  clearLabel = "Clear",
}: HotkeySettingProps) {
  const { settings, update } = useSettings();
  const [recording, setRecording] = useState(false);
  const { problem, setProblem, run } = useAction();
  const hotkey = settings?.quickSearchHotkey ?? null;
  // Asked again each time the hotkey changes, which settles it.
  const registered = useCommand(askHotkeyProblem, hotkey);
  const unregistered = registered.status === "ready" ? registered.data : null;
  // Recording by key, or clearing, takes away the button that had the
  // focus: it goes back to Change, not to the page.
  const change = useRef<HTMLButtonElement>(null);
  const refocus = useRef(false);
  useEffect(() => {
    if (recording || !refocus.current) return;
    refocus.current = false;
    change.current?.focus();
  }, [recording, hotkey]);

  function save(value: string | null) {
    refocus.current = true;
    void run(update({ quickSearchHotkey: value }));
  }

  function onRecordKey(event: ReactKeyboardEvent<HTMLButtonElement>) {
    if (isShortcut("nextControl", event)) return;
    event.preventDefault();
    event.stopPropagation();
    // The registry's `close` shortcut alone stops recording; with a
    // modifier, its key is the hotkey.
    if (isShortcut("close", event)) {
      refocus.current = true;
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
      <SettingRow label="Quick search hotkey" description={description}>
        <div className="hotkey">
          {recording ? (
            <button
              type="button"
              className="keys hotkey__recorder"
              autoFocus
              onKeyDown={onRecordKey}
              onBlur={() => setRecording(false)}
            >
              Press a shortcut…
            </button>
          ) : (
            <span className="hotkey__current">
              <span className="visually-hidden">Current hotkey: </span>
              {hotkey ? (
                <Keys keys={hotkeyKeys(hotkey)} />
              ) : (
                <kbd className="keys">{NO_HOTKEY}</kbd>
              )}
            </span>
          )}
          <Button
            ref={change}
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
              {clearLabel}
            </Button>
          )}
        </div>
      </SettingRow>
      <Problem title="The hotkey could not be changed" problem={problem} />
      {!problem && hotkey && unregistered && (
        <NoticeBanner tone="warning" title="The hotkey is not working">
          {unregistered}
        </NoticeBanner>
      )}
    </>
  );
}
