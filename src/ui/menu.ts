// How a context menu is asked for: a right click, or, as every action is
// reachable from the keyboard (NFR-12, D-88), the menu key or Shift+F10 on
// the focused entry; and where it then opens.

import type { KeyboardEvent, MouseEvent } from "react";

/** Whether `event` asks for the focused entry's menu: its key or Shift+F10. */
export function isMenuKey(event: KeyboardEvent): boolean {
  return event.key === "ContextMenu" || (event.shiftKey && event.key === "F10");
}

/**
 * Where a context menu opens: at the pointer for a click, under the entry
 * for the keyboard's menu key or Shift+F10.
 */
export function menuPoint(event: MouseEvent | KeyboardEvent): {
  x: number;
  y: number;
} {
  if ("clientX" in event && (event.clientX || event.clientY)) {
    return { x: event.clientX, y: event.clientY };
  }
  const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
  return { x: box.left + 16, y: box.bottom };
}
