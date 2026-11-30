import type { Theme } from "../bridge/generated/Theme";

/**
 * Where the last theme chosen is kept in the window, so the first paint of
 * the next launch is already in it while the core's settings load.
 */
const CACHE_KEY = "claudex.theme";

const THEMES: readonly Theme[] = ["dark", "light", "system"];

/** The media query that is true while macOS's appearance is light. */
const PREFERS_LIGHT = "(prefers-color-scheme: light)";

/** The theme last applied in this window, or dark, the default (D-62). */
export function cachedTheme(): Theme {
  try {
    const cached = localStorage.getItem(CACHE_KEY);
    return THEMES.find((theme) => theme === cached) ?? "dark";
  } catch {
    return "dark";
  }
}

function systemQuery(): MediaQueryList | null {
  return typeof window.matchMedia === "function"
    ? window.matchMedia(PREFERS_LIGHT)
    : null;
}

/** The colours `theme` shows now: match-the-system resolves to macOS's. */
export function resolveTheme(theme: Theme): "dark" | "light" {
  if (theme !== "system") return theme;
  return systemQuery()?.matches ? "light" : "dark";
}

/** Styles the whole interface in `theme`, as macOS's appearance is now. */
export function applyTheme(theme: Theme): void {
  document.documentElement.dataset.theme = resolveTheme(theme);
}

/**
 * Styles the whole interface in `theme`, and keeps doing so as macOS's
 * appearance changes while it is match-the-system. Returns what stops
 * following it.
 */
export function followTheme(theme: Theme): () => void {
  const apply = () => applyTheme(theme);
  apply();
  try {
    localStorage.setItem(CACHE_KEY, theme);
  } catch {
    // Without storage, the next launch paints dark until settings load.
  }
  const query = theme === "system" ? systemQuery() : null;
  query?.addEventListener("change", apply);
  return () => query?.removeEventListener("change", apply);
}
