import { type KeyboardEvent, useEffect, useRef } from "react";

type MenuItem = {
  label: string;
  onSelect: () => void;
  /** Why the item cannot be chosen now, shown as its tooltip; it stays
   * reachable, so the reason can be read. */
  disabled?: string | null;
};

type ContextMenuProps = {
  /** Where the pointer was, in the window. */
  at: { x: number; y: number };
  /** What the menu is for, read out. */
  label: string;
  items: readonly MenuItem[];
  onClose: () => void;
};

/**
 * A menu at the pointer, such as a list row's context menu: its first item
 * takes focus, arrows move between items, Enter chooses, and Esc, a click
 * elsewhere or a choice closes it.
 */
export function ContextMenu({ at, label, items, onClose }: ContextMenuProps) {
  const menu = useRef<HTMLUListElement>(null);

  useEffect(() => {
    menu.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    function onPointerDown(event: PointerEvent) {
      if (!menu.current?.contains(event.target as Node)) onClose();
    }
    window.addEventListener("pointerdown", onPointerDown, true);
    return () => window.removeEventListener("pointerdown", onPointerDown, true);
  }, [onClose]);

  function onKeyDown(event: KeyboardEvent<HTMLUListElement>) {
    event.stopPropagation();
    const entries = [
      ...(menu.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
    ];
    const at = entries.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      onClose();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      entries[(at + step + entries.length) % entries.length]?.focus();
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
              onClose();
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
