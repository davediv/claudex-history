// The mock build's theme as the address asks (`bun run dev:mock`):
// `?theme=dark|light|system` starts the first run, or the library, in that
// theme, as if chosen in Appearance before.

import type { Theme } from "./generated/Theme";
import type { MockOptions } from "./mock";

const THEMES: readonly Theme[] = ["dark", "light", "system"];

/**
 * `options` with the theme `search` asks for as the stored setting the mock
 * starts from, and as they are when it asks for none.
 */
export function withTheme(options: MockOptions, search: string): MockOptions {
  const asked = new URLSearchParams(search).get("theme");
  const theme = THEMES.find((name) => name === asked);
  return theme
    ? { ...options, settings: { ...options.settings, theme } }
    : options;
}
