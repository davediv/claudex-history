import { useSettings } from "../settings/useSettings";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import {
  ariaKeys,
  hotkeyKeys,
  keysLabel,
  type Place,
  PLACES,
  SHORTCUTS,
  type Shortcut,
} from "./registry";
import "./shortcuts.css";

/** One key, or combination, as macOS writes it, read out by name. */
function Keys({ keys }: { keys: string }) {
  const { shown, spoken } = keysLabel(keys);
  return (
    <kbd className="shortcuts__keys" aria-label={spoken}>
      {shown}
    </kbd>
  );
}

/** A shortcut's keys, each of its alternatives, and what it does. */
function Line({ action, keys }: { action: string; keys: readonly string[] }) {
  return (
    <div className="shortcuts__line">
      <dt className="shortcuts__combos">
        {keys.map((key, at) => (
          <span key={key}>
            {at > 0 && <span className="shortcuts__or"> or </span>}
            <Keys keys={key} />
          </span>
        ))}
      </dt>
      <dd className="shortcuts__action">{action}</dd>
    </div>
  );
}

/** Every shortcut in the registry, by where it works, in the sheet's order. */
function byPlace(): [Place, Shortcut[]][] {
  const all = Object.values(SHORTCUTS);
  return PLACES.map((place) => [
    place,
    all.filter((shortcut) => shortcut.place === place),
  ]);
}

/**
 * The shortcut sheet (D-88): every shortcut the registry binds, by where it
 * works, and the quick-search hotkey as the settings hold it. Command-/
 * opens it; Esc closes it, and focus goes back to where it was.
 */
export function ShortcutSheet({ onClose }: { onClose: () => void }) {
  const { settings } = useSettings();
  const hotkey = settings?.quickSearchHotkey ?? null;
  return (
    <Dialog
      title="Keyboard shortcuts"
      className="shortcuts"
      onClose={onClose}
      actions={
        <Button aria-keyshortcuts={ariaKeys("close")} onClick={onClose}>
          Close
        </Button>
      }
    >
      {/* It scrolls by key once focused, as it is on opening. */}
      <div
        className="shortcuts__places"
        role="region"
        aria-label="Shortcuts"
        tabIndex={0}
      >
        {byPlace().map(([place, shortcuts]) => (
          <section key={place} className="shortcuts__place">
            <h3 className="shortcuts__heading">{place}</h3>
            <dl className="shortcuts__list">
              {place === "Quick-search panel" && (
                <div className="shortcuts__line">
                  <dt className="shortcuts__combos">
                    {hotkey ? (
                      <Keys keys={hotkeyKeys(hotkey)} />
                    ) : (
                      <span className="shortcuts__or">None set</span>
                    )}
                  </dt>
                  <dd className="shortcuts__action">
                    Open the panel over any app; change it in Settings
                  </dd>
                </div>
              )}
              {shortcuts.map((shortcut) => (
                <Line
                  key={shortcut.action}
                  action={shortcut.action}
                  keys={shortcut.keys}
                />
              ))}
            </dl>
          </section>
        ))}
      </div>
    </Dialog>
  );
}
