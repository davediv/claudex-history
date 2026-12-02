// How a context menu is asked for: a right click, or, as every action is
// reachable from the keyboard (NFR-12, D-88), the menu key or Shift+F10 on
// the focused entry; and where it then opens.

import type { KeyboardEvent, MouseEvent } from "react";

import { isShortcut } from "../shortcuts/registry";

/** Whether `event` asks for the focused entry's menu: its key or Shift+F10. */
export function isMenuKey(event: KeyboardEvent): boolean {
  return isShortcut("menu", event);
}

/**
 * Where a context menu opens: at the pointer for a click, under the entry
 * for the keyboard's menu key or Shift+F10. The entry is the element the
 * key was pressed on, unless `entry` names it, as a list does for its
 * selected option.
 */
export function menuPoint(
  event: MouseEvent | KeyboardEvent,
  entry?: Element | null,
): {
  x: number;
  y: number;
} {
  if ("clientX" in event && (event.clientX || event.clientY)) {
    return { x: event.clientX, y: event.clientY };
  }
  const box = (
    entry ?? (event.currentTarget as Element)
  ).getBoundingClientRect();
  return { x: box.left + 16, y: box.bottom };
}
