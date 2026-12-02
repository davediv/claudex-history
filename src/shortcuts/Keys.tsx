import { keysLabel } from "./registry";
import "./shortcuts.css";

/**
 * One key, or combination, in the registry's notation ("Meta+/"), as macOS
 * writes it on a key cap (⌘/) and read out by name ("Command Slash"): the
 * symbols alone read badly aloud.
 */
export function Keys({ keys }: { keys: string }) {
  const { shown, spoken } = keysLabel(keys);
  return (
    <kbd className="keys">
      <span className="visually-hidden">{spoken}</span>
      <span aria-hidden="true">{shown}</span>
    </kbd>
  );
}
