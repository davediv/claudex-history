// The accessibility target (UI-P5-002, NFR-12, D-90): every screen passes
// an automated scan, rows and chips say what they are, indexing and search
// speak through live regions, text in any script reads in its direction, and
// Reduce Motion stills what moves. Contrast needs a laid-out page: the
// tokens' test computes it, and e2e/a11y.spec.ts scans the real screens in
// both themes.
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { BackendContext } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import { createMockBackend } from "../bridge/mock";
import mockData from "../bridge/mock-data.json";
import { QuickSearch } from "../panel/QuickSearch";
import { IndexProgress } from "../shell/IndexProgress";
import {
  renderShell,
  sidebar,
  stubTranscriptLayout,
  untilListed,
} from "../test/shell";

/** Every stylesheet under src, by path. */
const SHEETS = Object.entries(
  import.meta.glob<string>("../**/*.css", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
);

/** Every source file of the interface, by path. */
const SOURCES = Object.entries(
  import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}"], {
    query: "?raw",
    import: "default",
    eager: true,
  }),
);

/** The session whose reply is in Japanese and in Arabic. */
const SCRIPTS_TITLE = "Draft harbor release notes";
/** A phrase both sources said, which finds hits in several sessions. */
const PHRASE = "cobalt heron migration";
/** How long ago, as a row says it aloud: words, or a date. */
const SPOKEN_TIME =
  /(just now|\d+ (minute|hour|day|week)s? ago|[A-Z][a-z]+ \d{1,2}(, \d{4})?)/;

type User = ReturnType<typeof userEvent.setup>;

beforeEach(() => {
  localStorage.clear();
  stubTranscriptLayout();
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

/**
 * The serious and critical problems an automated scan finds in the page as
 * it stands, each as its rule and where. jsdom lays nothing out, so contrast
 * is left to the scan of the real page.
 */
async function scan(): Promise<string[]> {
  const result = await axe.run(document.body, {
    resultTypes: ["violations"],
    rules: { "color-contrast": { enabled: false } },
  });
  return result.violations
    .filter(
      (violation) =>
        violation.impact === "serious" || violation.impact === "critical",
    )
    .map(
      (violation) =>
        `${violation.id}: ${violation.nodes
          .map((node) => `${node.target.join(" ")} (${node.failureSummary})`)
          .join(", ")}`,
    );
}

/** Opens the list's session titled `title` and waits for its transcript. */
async function openSession(user: User, title: string) {
  await user.click(await untilListed(title));
  const transcript = await screen.findByRole("region", { name: "Transcript" });
  await within(transcript).findByRole("heading", { level: 2, name: title });
  await waitFor(() => expect(transcript.querySelector("article")).toBeTruthy());
  return within(transcript);
}

/** Types `text` into the main window's search field, and waits for hits. */
async function search(user: User, text: string) {
  await user.click(screen.getByRole("searchbox", { name: "Search" }));
  await user.keyboard(text);
  return screen.findByRole("listbox", { name: "Search results" });
}

/** The quick-search panel, on its own page. */
function renderPanel() {
  render(
    <BackendContext value={createMockBackend()}>
      <QuickSearch />
    </BackendContext>,
  );
}

describe("an automated scan of each screen", () => {
  it("finds nothing serious in the library and an open transcript, its tool calls expanded", async () => {
    const user = userEvent.setup();
    renderShell();
    const transcript = await openSession(user, SCRIPTS_TITLE);
    expect(await scan()).toEqual([]);
    const chips = transcript
      .getAllByRole("button")
      .filter((button) => button.getAttribute("aria-expanded") === "false");
    for (const chip of chips) await user.click(chip);
    expect(await scan()).toEqual([]);
  });

  it("finds nothing serious in search results", async () => {
    const user = userEvent.setup();
    renderShell();
    await untilListed(SCRIPTS_TITLE);
    await search(user, PHRASE);
    expect(await scan()).toEqual([]);
  });

  it("finds nothing serious in a project's timeline", async () => {
    const user = userEvent.setup();
    renderShell();
    await untilListed(SCRIPTS_TITLE);
    await user.click(
      sidebar()
        .getAllByRole("button")
        .find(
          (button) =>
            button.querySelector(".sidebar__label")?.textContent ===
            "quartz-app",
        )!,
    );
    await screen.findByRole("region", { name: "Timeline" });
    expect(await scan()).toEqual([]);
  });

  it("finds nothing serious in stats", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.click(await sidebar().findByRole("button", { name: "Stats" }));
    const stats = await screen.findByRole("region", { name: "Stats" });
    await within(stats).findAllByRole("table");
    expect(await scan()).toEqual([]);
  });

  it("finds nothing serious in settings and the shortcut sheet", async () => {
    const user = userEvent.setup();
    renderShell();
    await untilListed(SCRIPTS_TITLE);
    await user.keyboard("{Meta>},{/Meta}");
    const settings = await screen.findByRole("dialog", { name: "Settings" });
    await waitFor(() =>
      expect(within(settings).queryByText("Measuring…")).toBeNull(),
    );
    expect(await scan()).toEqual([]);
    await user.keyboard("{Escape}{Meta>}/{/Meta}");
    await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    expect(await scan()).toEqual([]);
  });

  it("finds nothing serious in any step of the first run", async () => {
    const user = userEvent.setup();
    renderShell(createMockBackend({ settings: { firstRunDone: false } }));
    for (const step of [
      "Welcome to Claudex History",
      "What it keeps",
      "How you open it",
    ]) {
      await screen.findByRole("dialog", { name: step });
      expect(await scan(), step).toEqual([]);
      await user.click(
        screen.getByRole("button", { name: /^(Continue|Open the library)$/ }),
      );
    }
  });

  it("finds nothing serious in the quick-search panel, empty and with hits", async () => {
    const user = userEvent.setup();
    renderPanel();
    await user.click(await screen.findByRole("searchbox", { name: "Search" }));
    expect(await scan()).toEqual([]);
    await user.keyboard(PHRASE);
    await screen.findByRole("listbox", { name: "Quick search results" });
    expect(await scan()).toEqual([]);
  });
});

describe("what rows and chips say", () => {
  it("names a session's row by its title, source, project and time, in the list, a timeline and the panel", async () => {
    const user = userEvent.setup();
    renderShell();
    const named = new RegExp(
      `^${SCRIPTS_TITLE}, Claude Code, harbor-cli, ${SPOKEN_TIME.source}`,
    );
    await untilListed(SCRIPTS_TITLE);
    // Heard in words: never the badge's letters nor "3h".
    expect(
      screen
        .getByRole("option", { name: named })
        .querySelector(".visually-hidden")?.textContent,
    ).not.toMatch(/\b\d+[mhdw]\b|\bCC\b/);

    await user.click(
      sidebar()
        .getAllByRole("button")
        .find(
          (button) =>
            button.querySelector(".sidebar__label")?.textContent ===
            "harbor-cli",
        )!,
    );
    const timeline = within(
      await screen.findByRole("region", { name: "Timeline" }),
    );
    expect(await timeline.findByRole("button", { name: named })).toBeTruthy();
    cleanup();

    renderPanel();
    await user.click(await screen.findByRole("searchbox", { name: "Search" }));
    await user.keyboard("harbor release");
    const results = await screen.findByRole("listbox", {
      name: "Quick search results",
    });
    expect(
      within(results).getByRole("option", {
        name: new RegExp(`${named.source}.*; `),
      }),
    ).toBeTruthy();
  });

  it("says whether a tool call's chip is collapsed or expanded", async () => {
    const user = userEvent.setup();
    renderShell();
    const transcript = await openSession(user, "Fix search ranking");
    const chip = transcript
      .getAllByRole("button")
      .find(
        (button) =>
          button.classList.contains("chip") &&
          button.querySelector(".chip__tool") &&
          button.getAttribute("aria-expanded") === "false",
      )!;
    expect(chip.textContent).not.toBe("");
    await user.click(chip);
    expect(chip.getAttribute("aria-expanded")).toBe("true");
    await user.click(chip);
    expect(chip.getAttribute("aria-expanded")).toBe("false");
  });
});

describe("live regions", () => {
  const running: IndexStatus = {
    ...(mockData.indexStatus as IndexStatus),
    running: true,
    lastRun: null,
    progress: { job: "index", done: 0, total: 20 },
  };

  it("say how indexing is going, by quarters, in one region that stays", async () => {
    const backend = createMockBackend({ indexStatus: running });
    render(
      <BackendContext value={backend}>
        <IndexProgress />
      </BackendContext>,
    );
    const region = await screen.findByRole("status");
    expect(region.textContent).toBe("Indexing sessions…");
    const at = (done: number) =>
      act(() =>
        backend.emit("indexStatus", {
          ...running,
          progress: { job: "index", done, total: 20 },
        }),
      );
    at(4);
    expect(region.textContent).toBe("Indexing sessions…");
    at(5);
    expect(region.textContent).toBe("Indexing sessions… 25% done");
    at(11);
    expect(region.textContent).toBe("Indexing sessions… 50% done");
    act(() => backend.emit("indexStatus", mockData.indexStatus as IndexStatus));
    expect(screen.getByRole("status")).toBe(region);
    expect(region.textContent).toMatch(/^(Indexed|Up to date)/);
  });

  it("say how many hits a search found, and when it found none, in one region that stays", async () => {
    const user = userEvent.setup();
    renderShell();
    await untilListed(SCRIPTS_TITLE);
    const results = await search(user, PHRASE);
    const pane = results.closest(".search") as HTMLElement;
    const region = await waitFor(() => {
      const found = within(pane)
        .getAllByRole("status")
        .find((status) => /hits? in/.test(status.textContent ?? ""));
      expect(found).toBeTruthy();
      return found!;
    });
    const sessions = within(results).getAllByRole("group").length;
    expect(region.textContent).toMatch(
      new RegExp(`^\\d+ hits? in ${sessions} sessions?$`),
    );
    expect(region.className).toBe("visually-hidden");

    await user.keyboard(" zzzqqq");
    await waitFor(() => expect(region.textContent).toBe("No matches"));
    expect(region.isConnected).toBe(true);
  });
});

describe("text in any script", () => {
  it("lets each paragraph read in its own direction, and keeps code left to right", async () => {
    const user = userEvent.setup();
    renderShell();
    const transcript = await openSession(user, SCRIPTS_TITLE);
    expect(
      transcript
        .getByRole("heading", { level: 2, name: SCRIPTS_TITLE })
        .getAttribute("dir"),
    ).toBe("auto");
    const arabic = transcript.getByText(/^ملخص:/);
    expect(arabic.closest("p")?.getAttribute("dir")).toBe("auto");
    const japanese = transcript.getByText(/^要約:/);
    expect(japanese.closest("p")?.getAttribute("dir")).toBe("auto");
    expect(arabic.closest("p")).not.toBe(japanese.closest("p"));
    const code = await waitFor(() => {
      const block = document.querySelector(".markdown pre");
      expect(block).toBeTruthy();
      return block!;
    });
    expect(code.closest("[dir]")).toBeNull();
    expect(
      screen
        .getByRole("listbox", { name: "Sessions" })
        .querySelector(".list-row__title")
        ?.getAttribute("dir"),
    ).toBe("auto");
  });

  it("lays out Markdown by its start and end, never by left and right", () => {
    const transcript = SHEETS.find(([path]) =>
      path.endsWith("transcript/transcript.css"),
    )![1];
    const markdown = [...transcript.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter(
      ([, selector]) => selector.includes(".markdown"),
    );
    expect(markdown.length).toBeGreaterThan(5);
    for (const [, selector, body] of markdown) {
      expect(body, selector.trim()).not.toMatch(
        /(padding|margin|border)-(left|right)|text-align:\s*(left|right)/,
      );
    }
  });
});

describe("Reduce Motion", () => {
  /** The rules inside a stylesheet's Reduce Motion blocks, as text. */
  function reduced(css: string): string {
    let inside = "";
    for (const at of css.matchAll(
      /@media \(prefers-reduced-motion: reduce\)/g,
    )) {
      let depth = 0;
      let end = at.index;
      for (; end < css.length; end += 1) {
        if (css[end] === "{") depth += 1;
        if (css[end] === "}" && --depth === 0) break;
      }
      inside += css.slice(css.indexOf("{", at.index) + 1, end);
    }
    return inside;
  }

  it("zeroes every transition, which runs on the duration tokens", () => {
    const tokens = SHEETS.find(([path]) => path.endsWith("ui/tokens.css"))![1];
    const zeroed = reduced(tokens);
    const durations = [...tokens.matchAll(/(--duration-[\w-]+):/g)].map(
      ([, name]) => name,
    );
    expect(durations.length).toBeGreaterThan(0);
    for (const name of new Set(durations)) {
      expect(zeroed, name).toMatch(new RegExp(`${name}:\\s*0m?s`));
    }
    for (const [path, css] of SHEETS) {
      for (const [, value] of css.matchAll(
        /transition(?:-duration)?:\s*([^;]+);/g,
      )) {
        for (const part of value.split(",")) {
          expect(part, path).toMatch(/var\(--duration-/);
          expect(part.replace(/var\([^)]*\)/g, ""), path).not.toMatch(/\d+m?s/);
        }
      }
    }
  });

  it("stops every animation, and never scrolls smoothly", () => {
    let animated = 0;
    for (const [path, css] of SHEETS) {
      const still = reduced(css);
      for (const [, selector, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
        const animation = /animation(?:-name)?:\s*([^;]+);/.exec(body)?.[1];
        if (!animation || animation.trim() === "none") continue;
        if (still.includes(body)) continue;
        animated += 1;
        const name = selector.trim();
        const stopped = [...still.matchAll(/([^{}]+)\{([^{}]*)\}/g)].some(
          ([, other, rule]) =>
            other.trim() === name && /animation:\s*none/.test(rule),
        );
        expect(stopped, `${path}: ${name}`).toBe(true);
      }
      expect(css, path).not.toMatch(/scroll-behavior:\s*smooth/);
    }
    expect(animated).toBeGreaterThan(0);
    for (const [path, source] of SOURCES) {
      expect(source, path).not.toMatch(/behavior:\s*["']smooth["']/);
    }
  });
});
