import { useSettings } from "../settings/useSettings";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Keys } from "./Keys";
import {
  ariaKeys,
  hotkeyKeys,
  NO_HOTKEY,
  PLACES,
  SHORTCUTS,
  type Shortcut,
  type ShortcutPlace,
} from "./registry";
import "./shortcuts.css";

/**
 * A shortcut's keys, each of its alternatives, and what it does; with no
 * keys, that none is set.
 */
function Line({ action, keys }: { action: string; keys: readonly string[] }) {
  return (
    <div className="shortcuts__line">
      <dt className="shortcuts__combos">
        {keys.length === 0 && (
          <span className="shortcuts__or">{NO_HOTKEY}</span>
        )}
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
const BY_PLACE: readonly [ShortcutPlace, Shortcut[]][] = PLACES.map((place) => [
  place,
  Object.values(SHORTCUTS).filter((shortcut) => shortcut.place === place),
]);

/**
 * The shortcut sheet (D-88): every shortcut the registry binds, by where it
 * works, and the quick-search hotkey as the settings hold it. The
 * registry's `shortcuts` shortcut opens it and its `close` shortcut closes
 * it, focus going back to where it was.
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
        {BY_PLACE.map(([place, shortcuts]) => (
          <section key={place} className="shortcuts__place">
            <h3 className="shortcuts__heading">{place}</h3>
            <dl className="shortcuts__list">
              {place === "Quick-search panel" && (
                <Line
                  action="Open the panel over any app; change it in Settings"
                  keys={hotkey ? [hotkeyKeys(hotkey)] : []}
                />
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
