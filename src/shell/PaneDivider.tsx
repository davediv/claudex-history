import { type KeyboardEvent, type PointerEvent, useRef } from "react";

import { shortcutKey } from "../shortcuts/registry";

type PaneDividerProps = {
  /** Which pane it resizes, for its accessible name. */
  label: string;
  /** The pane's current width. */
  width: number;
  min: number;
  max: number;
  onResize: (width: number) => void;
};

const STEP = 16;

/**
 * The width the pane before `divider` is drawn at. The grid can show a pane
 * narrower than its chosen width, so moves start from what is on screen.
 */
function shownWidth(divider: HTMLElement, chosen: number): number {
  const pane = divider.previousElementSibling;
  const shown = pane ? Math.round(pane.getBoundingClientRect().width) : 0;
  return shown > 0 ? shown : chosen;
}

/**
 * The line between two panes, a window splitter: dragging it resizes the
 * pane before it, and so do the registry's `resizePane` keys once it has
 * focus. It is in the Tab order between its panes, so every pane can be
 * resized by keyboard (US-08, NFR-12).
 */
export function PaneDivider({
  label,
  width,
  min,
  max,
  onResize,
}: PaneDividerProps) {
  const drag = useRef<{ x: number; width: number } | null>(null);

  function onPointerDown(event: PointerEvent<HTMLDivElement>) {
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag.current = {
      x: event.clientX,
      width: shownWidth(event.currentTarget, width),
    };
  }

  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    if (drag.current) {
      onResize(drag.current.width + event.clientX - drag.current.x);
    }
  }

  function onPointerEnd(event: PointerEvent<HTMLDivElement>) {
    drag.current = null;
    event.currentTarget.releasePointerCapture?.(event.pointerId);
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const key = shortcutKey("resizePane", event);
    if (!key) return;
    event.preventDefault();
    const from = shownWidth(event.currentTarget, width);
    const next: Record<typeof key, number> = {
      ArrowLeft: from - STEP,
      ArrowRight: from + STEP,
      Home: min,
      End: max,
    };
    onResize(next[key]);
  }

  return (
    <div
      className="pane-divider"
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={width}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerEnd}
      onPointerCancel={onPointerEnd}
      onKeyDown={onKeyDown}
    />
  );
}
