import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

import { isShortcut, shortcutKey, UP_DOWN } from "../shortcuts/registry";
import { wrap } from "./range";

/** One choice of a menu. */
export type MenuItem = {
  label: string;
  onSelect: () => void;
  /**
   * Why the item cannot be chosen now, shown as its tooltip; it stays
   * reachable, so the reason can be read.
   */
  disabled?: string | null;
};

type ContextMenuProps = {
  /** Where the pointer was, in the window. */
  at: { x: number; y: number };
  /** What the menu is for, read out. */
  label: string;
  items: readonly MenuItem[];
  /**
   * Kept the same between renders, as with `useCallback`, or the menu
   * listens for clicks elsewhere anew on every render.
   */
  onClose: () => void;
  /**
   * The button that opens it, if one does: a press on it is left to the
   * button, so pressing it again closes the menu rather than reopening it.
   */
  opener?: RefObject<HTMLElement | null>;
  /**
   * Where focus goes once the keys or a choice close the menu: the opener
   * when not given. A click elsewhere leaves focus where it lands.
   */
  returnFocus?: HTMLElement | null;
};

/**
 * A menu at the pointer, such as a list row's context menu: its first item
 * takes focus as it opens, the registry's `menuMove` keys move between
 * items, pressing one chooses it, and its `close` shortcut, moving on to
 * the next control, a click elsewhere or a choice closes it.
 */
export function ContextMenu({
  at,
  label,
  items,
  onClose,
  opener,
  returnFocus,
}: ContextMenuProps) {
  const menu = useRef<HTMLUListElement>(null);

  // Focus moves in once, as it opens.
  useEffect(() => {
    menu.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
  }, []);

  useEffect(() => {
    function onPointerDown(event: PointerEvent) {
      const target = event.target as Node;
      if (menu.current?.contains(target)) return;
      if (opener?.current?.contains(target)) return;
      onClose();
    }
    window.addEventListener("pointerdown", onPointerDown, true);
    return () => window.removeEventListener("pointerdown", onPointerDown, true);
  }, [onClose, opener]);

  /** Closes it from within, focus going back where it belongs. */
  function close() {
    (returnFocus ?? opener?.current)?.focus();
    onClose();
  }

  function onKeyDown(event: KeyboardEvent<HTMLUListElement>) {
    event.stopPropagation();
    const entries = [
      ...(menu.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
    ];
    const at = entries.indexOf(document.activeElement as HTMLElement);
    const move = shortcutKey("menuMove", event);
    if (isShortcut("close", event) || isShortcut("nextControl", event)) {
      event.preventDefault();
      close();
    } else if (move) {
      event.preventDefault();
      entries[wrap(at, UP_DOWN[move], entries.length)]?.focus();
    }
  }

  return (
    <ul
      ref={menu}
      className="context-menu"
      role="menu"
      aria-label={label}
      style={{ left: at.x, top: at.y }}
      onKeyDown={onKeyDown}
    >
      {items.map((item) => (
        <li key={item.label} role="none">
          <button
            type="button"
            role="menuitem"
            className="context-menu__item"
            tabIndex={-1}
            aria-disabled={item.disabled ? true : undefined}
            title={item.disabled ?? undefined}
            onClick={() => {
              if (item.disabled) return;
              close();
              item.onSelect();
            }}
          >
            {item.label}
          </button>
        </li>
      ))}
    </ul>
  );
}
