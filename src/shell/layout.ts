// The shell's pane layout: widths within their limits, remembered between
// launches (D-89).

export type Layout = {
  /** The sidebar's width in pixels. */
  sidebar: number;
  /** The list pane's width in pixels; the detail pane takes the rest. */
  list: number;
  sidebarCollapsed: boolean;
};

export const SIDEBAR = { min: 160, max: 360, initial: 220 } as const;
export const LIST = { min: 240, max: 640, initial: 340 } as const;
/** The detail pane never gets narrower than this when space allows. */
export const DETAIL_MIN = 360;

export const DEFAULT_LAYOUT: Layout = {
  sidebar: SIDEBAR.initial,
  list: LIST.initial,
  sidebarCollapsed: false,
};

const STORAGE_KEY = "claudex.layout";

function clamp(value: number, min: number, max: number): number {
  return Math.round(Math.min(Math.max(value, min), max));
}

/** The widest the list pane can be in `available` pixels, if known. */
function listMax(layout: Layout, available: number): number {
  if (available <= 0) return LIST.max;
  const sidebar = layout.sidebarCollapsed ? 0 : layout.sidebar;
  return Math.max(
    LIST.min,
    Math.min(LIST.max, available - sidebar - DETAIL_MIN),
  );
}

/** `layout` with `pane` set to `width`, kept within the pane's limits. */
export function resize(
  layout: Layout,
  pane: "sidebar" | "list",
  width: number,
  available = 0,
): Layout {
  if (pane === "sidebar") {
    const next = { ...layout, sidebar: clamp(width, SIDEBAR.min, SIDEBAR.max) };
    return {
      ...next,
      list: clamp(next.list, LIST.min, listMax(next, available)),
    };
  }
  return {
    ...layout,
    list: clamp(width, LIST.min, listMax(layout, available)),
  };
}

/** The layout saved by the last session, or the default. */
export function loadLayout(storage: Storage = localStorage): Layout {
  try {
    const saved: unknown = JSON.parse(storage.getItem(STORAGE_KEY) ?? "null");
    if (typeof saved !== "object" || saved === null) return DEFAULT_LAYOUT;
    const { sidebar, list, sidebarCollapsed } = saved as Partial<Layout>;
    return {
      sidebar:
        typeof sidebar === "number"
          ? clamp(sidebar, SIDEBAR.min, SIDEBAR.max)
          : SIDEBAR.initial,
      list:
        typeof list === "number"
          ? clamp(list, LIST.min, LIST.max)
          : LIST.initial,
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
