// The shell's design tokens: defined once per theme, used everywhere, and
// readable (WCAG AA) in both themes.
import { describe, expect, it } from "vitest";

import TOKENS from "../ui/tokens.css?raw";

/** Every other stylesheet under src, by path. */
const SHEETS = Object.entries(
  import.meta.glob<string>(["../**/*.css", "!../ui/tokens.css"], {
    query: "?raw",
    import: "default",
    eager: true,
  }),
);

/** The colour tokens a theme block defines, by name. */
function themeColours(selector: string): Map<string, string> {
  const start = TOKENS.indexOf(selector);
  const block = TOKENS.slice(
    TOKENS.indexOf("{", start) + 1,
    TOKENS.indexOf("}", start),
  );
  return new Map(
    [...block.matchAll(/(--color-[\w-]+):\s*(#[0-9a-f]{6});/gi)].map(
      ([, name, value]) => [name, value.toLowerCase()],
    ),
  );
}

const THEMES = {
  dark: themeColours('[data-theme="dark"]'),
  light: themeColours('[data-theme="light"]'),
};

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((at) => {
    const channel = parseInt(hex.slice(at, at + 2), 16) / 255;
    return channel <= 0.03928
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

const SURFACES = [
  "--color-bg",
  "--color-surface",
  "--color-surface-raised",
  "--color-surface-selected",
];

/**
 * Text and the backgrounds it sits on; each pair needs 4.5:1. The accent
 * and the tones also colour links, notes and essential icons, such as a
 * starred session's star, on the plain surfaces.
 */
const TEXT_PAIRS: [string, string][] = [
  ...[
    "--color-text",
    "--color-text-secondary",
    "--color-text-muted",
    "--color-accent",
    "--color-info-text",
    "--color-success-text",
    "--color-warning-text",
    "--color-danger-text",
  ].flatMap((text) =>
    SURFACES.map((surface): [string, string] => [text, surface]),
  ),
  ["--color-on-accent", "--color-accent"],
  ["--color-on-accent", "--color-accent-hover"],
  ["--color-claude-text", "--color-claude-bg"],
  ["--color-codex-text", "--color-codex-bg"],
  ["--color-info-text", "--color-info-bg"],
  ["--color-success-text", "--color-success-bg"],
  ["--color-warning-text", "--color-warning-bg"],
  ["--color-danger-text", "--color-danger-bg"],
];

describe("shell design tokens", () => {
  it("define every colour in both themes", () => {
    expect([...THEMES.dark.keys()].sort()).toEqual(
      [...THEMES.light.keys()].sort(),
    );
    expect(THEMES.dark.size).toBeGreaterThan(20);
  });

  it.each(Object.entries(THEMES))(
    "meet WCAG AA contrast for text in the %s theme",
    (_theme, colours) => {
      for (const [text, background] of TEXT_PAIRS) {
        const ratio = contrast(colours.get(text)!, colours.get(background)!);
        expect(ratio, `${text} on ${background}`).toBeGreaterThanOrEqual(4.5);
      }
      for (const surface of SURFACES) {
        const ratio = contrast(
          colours.get("--color-focus")!,
          colours.get(surface)!,
        );
        expect(ratio, `focus ring on ${surface}`).toBeGreaterThanOrEqual(3);
      }
    },
  );

  it("are the only colours in the shell's stylesheets, so a theme restyles all of it", () => {
    expect(SHEETS.map(([path]) => path)).toContain("../ui/base.css");
    for (const [path, css] of SHEETS) {
      expect(css, path).not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(/i);
    }
  });
});
