// Where a menu opens, and the state of one that is open: a context menu, for
// a right click or, as every action is reachable from the keyboard (NFR-12,
// D-88), the registry's menu key on the focused entry; and a menu that a
// button opens and closes.

import {
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
  useCallback,
  useRef,
  useState,
} from "react";

import { isShortcut } from "../shortcuts/registry";

/** A point in the window, where a menu opens. */
type Point = { x: number; y: number };

/**
 * The gap between an element and a menu opened under it, in pixels: enough
 * for the menu's border and shadow to stand apart from the element's.
 */
const GAP = 4;

/**
 * Where a menu opens under `element`: at its left edge, as a pull-down menu
 * on macOS does, just below it. A button's menu and a context menu opened
 * from the keyboard both open here, so they line up the same way.
 */
function below(element: Element): Point {
  const box = element.getBoundingClientRect();
  return { x: box.left, y: box.bottom + GAP };
}

/**
 * Where a context menu opens: at the pointer for a click, under the entry
 * for the keyboard. The entry is the element the key was pressed on, or,
 * in a widget that keeps its focus and names its current item instead
 * (aria-activedescendant), as the session list does, that item.
 */
export function menuPoint(event: MouseEvent | KeyboardEvent): Point {
  if ("clientX" in event && (event.clientX || event.clientY)) {
    return { x: event.clientX, y: event.clientY };
  }
  const target = event.currentTarget as Element;
  const active = target.getAttribute("aria-activedescendant");
  return below((active && document.getElementById(active)) || target);
}

/**
 * A menu a button opens under itself: where it is open, or null; `toggle`
 * for the button's press, which opens it or, open, closes it, the focus
 * staying on the button; `close` for the menu; and `opener`, the button's
 * ref.
 */
export function useMenuButton() {
  const [menu, setMenu] = useState<Point | null>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => setMenu(null), []);
  function toggle() {
    const button = opener.current;
    if (menu) {
      button?.focus();
      close();
    } else if (button) {
      setMenu(below(button));
    }
  }
  return { menu, toggle, close, opener };
}

/**
 * A context menu open for `item`, where it was asked for, and where focus
 * goes back to once it closes.
 */
export type OpenMenu<T> = Point & { item: T; returnFocus: HTMLElement | null };

/**
 * Where focus goes back to once a context menu opened on `entry` closes:
 * `home`, when given, or the entry.
 */
function returnTo(
  entry: EventTarget,
  home?: RefObject<HTMLElement | null>,
): HTMLElement | null {
  return home?.current ?? (entry as HTMLElement);
}

/**
 * The context menu of a list's entries: the one open, if any; `open`, which
 * opens it for an entry from a right click or a key press on it, the
 * browser's own menu kept away; and `close`. Focus goes back to `home` once
 * it closes, when the entries do not take focus themselves, such as a
 * listbox's options; to the entry otherwise. `open` and `close` are kept the
 * same between renders, so memoised entries need not render again.
 */
export function useContextMenu<T>(home?: RefObject<HTMLElement | null>) {
  const [menu, setMenu] = useState<OpenMenu<T> | null>(null);
  const open = useCallback(
    (item: T, event: MouseEvent | KeyboardEvent) => {
      event.preventDefault();
      setMenu({
        item,
        ...menuPoint(event),
        returnFocus: returnTo(event.currentTarget, home),
      });
    },
    [home],
  );
  const close = useCallback(() => setMenu(null), []);
  return { menu, open, close };
}

/**
 * An entry's handlers that call `open` for its context menu: on a right
 * click, and on the registry's menu key while the entry has focus.
 */
export function menuHandlers(
  open: (event: MouseEvent | KeyboardEvent) => void,
) {
  return {
    onContextMenu: (event: MouseEvent) => open(event),
    onKeyDown: (event: KeyboardEvent) => {
      if (isShortcut("menu", event)) open(event);
    },
  };
}
