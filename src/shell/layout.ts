// The shell's pane layout: the widths the person chose, within each pane's
// limits, remembered between launches (D-89). The grid in shell.css fits
// them to the window, shrinking the list before the detail pane gets
// narrower than `--detail-min`.

import { clamp } from "../ui/range";

export type Layout = {
  /** The sidebar's width in pixels. */
  sidebar: number;
  /** The list pane's width in pixels; the detail pane takes the rest. */
  list: number;
  sidebarCollapsed: boolean;
};

type Limits = { min: number; max: number; initial: number };

export const SIDEBAR: Limits = { min: 160, max: 360, initial: 220 };
export const LIST: Limits = { min: 240, max: 640, initial: 340 };

export const DEFAULT_LAYOUT: Layout = {
  sidebar: SIDEBAR.initial,
  list: LIST.initial,
  sidebarCollapsed: false,
};

const STORAGE_KEY = "claudex.layout";

/** `width` within `limits`, or the pane's initial width if it isn't one. */
function fit(width: unknown, limits: Limits): number {
  if (typeof width !== "number" || !Number.isFinite(width)) {
    return limits.initial;
  }
  return Math.round(clamp(width, limits.min, limits.max));
}

/**
 * `layout` with `pane` at `width`, within the pane's limits. The same object
 * comes back when nothing changes, so a drag past a limit renders nothing.
 */
export function resize(
  layout: Layout,
  pane: "sidebar" | "list",
  width: number,
): Layout {
  const fitted = fit(width, pane === "sidebar" ? SIDEBAR : LIST);
  return fitted === layout[pane] ? layout : { ...layout, [pane]: fitted };
}

/** `layout` with the sidebar shown if hidden, and hidden if shown. */
export function toggleSidebar(layout: Layout): Layout {
  return { ...layout, sidebarCollapsed: !layout.sidebarCollapsed };
}

/** The layout saved by the last session, or the default. */
export function loadLayout(storage: Storage = localStorage): Layout {
  try {
    const saved: unknown = JSON.parse(storage.getItem(STORAGE_KEY) ?? "null");
    if (typeof saved !== "object" || saved === null) return DEFAULT_LAYOUT;
    const { sidebar, list, sidebarCollapsed } = saved as Partial<
      Record<keyof Layout, unknown>
    >;
    return {
      sidebar: fit(sidebar, SIDEBAR),
      list: fit(list, LIST),
      sidebarCollapsed: sidebarCollapsed === true,
    };
  } catch {
    return DEFAULT_LAYOUT;
  }
}

export function saveLayout(
  layout: Layout,
  storage: Storage = localStorage,
): void {
  try {
    storage.setItem(STORAGE_KEY, JSON.stringify(layout));
  } catch {
    // Storage full or unavailable: the layout just isn't remembered.
  }
}
