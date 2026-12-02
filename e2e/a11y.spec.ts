// The accessibility target on the real page (UI-P5-002, NFR-12, D-90), in
// Chromium against the mock backend like the journeys: an automated scan of
// every screen in both themes, contrast included, which jsdom cannot
// measure; Arabic and Japanese laid out in their directions and unclipped;
// and Reduce Motion stilling what moves. `bunx playwright test a11y`.
import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page, test } from "@playwright/test";

import EXPECTED from "../fixtures/expected.json" with { type: "json" };

/** The title of the fixture session `key`. */
function titleOf(key: string): string {
  const title = EXPECTED.sessions.find((entry) => entry.key === key)?.title;
  if (!title) throw new Error(`The fixture session ${key} has no title`);
  return title;
}

/** The session whose reply is in Japanese and in Arabic. */
const SCRIPTS_TITLE = titleOf("cc-multifolder");
/** A session with tool calls to expand. */
const TOOLS_TITLE = titleOf("cc-main");
/** The phrase both sources said, which finds hits in several sessions. */
const PHRASE = EXPECTED.markers.bothSources;
const THEMES = ["dark", "light"] as const;

/**
 * The serious and critical problems the scan finds against WCAG 2.2 A and
 * AA, each as its rule, where, and why.
 */
async function scan(page: Page): Promise<string[]> {
  const result = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  return result.violations
    .filter(
      (violation) =>
        violation.impact === "serious" || violation.impact === "critical",
    )
    .flatMap((violation) =>
      violation.nodes.map(
        (node) =>
          `${violation.id}: ${node.target.join(" ")} (${node.failureSummary})`,
      ),
    );
}

/**
 * Shows the page in `theme`, as the Appearance setting does, once its
 * colours have eased in: a scan mid-transition reads colours no theme has.
 */
async function showTheme(page: Page, theme: (typeof THEMES)[number]) {
  await page.evaluate((chosen) => {
    document.documentElement.dataset.theme = chosen;
  }, theme);
  await page.waitForFunction(() =>
    document
      .getAnimations()
      .every((animation) => animation.playState !== "running"),
  );
}

/** The main window's list of sessions, once it has rows. */
async function library(page: Page): Promise<Locator> {
  await page.goto("/");
  const list = page.getByRole("listbox", { name: "Sessions" });
  await expect(list.getByRole("option").first()).toBeVisible();
  return list;
}

/** Opens the session titled `title` from the list. */
async function openSession(page: Page, title: string): Promise<Locator> {
  const list = await library(page);
  await list.getByRole("option", { name: title }).first().click();
  const transcript = page.getByRole("region", { name: "Transcript" });
  await expect(
    transcript.getByRole("heading", { level: 2, name: title }),
  ).toBeVisible();
  await expect(transcript.locator("article").first()).toBeVisible();
  return transcript;
}

/** Goes to the sidebar's item named `name`. */
async function sidebarItem(page: Page, name: string) {
  await page
    .getByRole("navigation", { name: "Sidebar" })
    .getByRole("button")
    .filter({ has: page.locator(".sidebar__label", { hasText: name }) })
    .first()
    .click();
}

/** Each screen, brought to the state the scan reads. */
const SCREENS: { name: string; show: (page: Page) => Promise<void> }[] = [
  {
    name: "the library and a transcript in two scripts",
    show: async (page) => {
      await openSession(page, SCRIPTS_TITLE);
    },
  },
  {
    name: "a transcript with its tool calls expanded",
    show: async (page) => {
      const transcript = await openSession(page, TOOLS_TITLE);
      const chips = transcript.locator(
        "button.chip[aria-expanded=false]:has(.chip__tool)",
      );
      for (let open = 0; open < 3 && (await chips.count()) > 0; open += 1) {
        await chips.first().click();
      }
    },
  },
  {
    name: "search results",
    show: async (page) => {
      await library(page);
      await page.getByRole("searchbox", { name: "Search" }).fill(PHRASE);
      await expect(
        page
          .getByRole("listbox", { name: "Search results" })
          .getByRole("option")
          .first(),
      ).toBeVisible();
    },
  },
  {
    name: "a project's timeline",
    show: async (page) => {
      await library(page);
      await sidebarItem(page, "quartz-app");
      await expect(
        page
          .getByRole("region", { name: "Timeline" })
          .getByRole("button")
          .first(),
      ).toBeVisible();
    },
  },
  {
    name: "stats",
    show: async (page) => {
      await library(page);
      await page
        .getByRole("navigation", { name: "Sidebar" })
        .getByRole("button", { name: "Stats" })
        .click();
      await expect(
        page.getByRole("region", { name: "Stats" }).getByRole("table").first(),
      ).toBeVisible();
    },
  },
  {
    name: "settings",
    show: async (page) => {
      await library(page);
      await page.keyboard.press("Meta+Comma");
      const settings = page.getByRole("dialog", { name: "Settings" });
      await expect(settings).toBeVisible();
      await expect(settings.getByText("Measuring…")).toHaveCount(0);
    },
  },
  {
    name: "the shortcut sheet",
    show: async (page) => {
      await library(page);
      await page.keyboard.press("Meta+Slash");
      await expect(
        page.getByRole("dialog", { name: "Keyboard shortcuts" }),
      ).toBeVisible();
    },
  },
  {
    name: "the first run",
    show: async (page) => {
      await page.goto("/?firstrun=both");
      await expect(
        page.getByRole("dialog", { name: "Welcome to Claudex History" }),
      ).toBeVisible();
      await expect(page.getByText("Looking for Claude Code")).toHaveCount(0);
    },
  },
  {
    name: "the quick-search panel with hits",
    show: async (page) => {
      await page.goto("/#panel");
      await page.getByRole("searchbox", { name: "Search" }).fill("harbor");
      await expect(
        page
          .getByRole("listbox", { name: "Quick search results" })
          .getByRole("option")
          .first(),
      ).toBeVisible();
    },
  },
];

for (const theme of THEMES) {
  test.describe(`the ${theme} theme`, () => {
    for (const screen of SCREENS) {
      test(`${screen.name} has no serious or critical problem`, async ({
        page,
      }) => {
        await screen.show(page);
        await showTheme(page, theme);
        expect(await scan(page)).toEqual([]);
      });
    }
  });
}

test("each step of the first run has no serious or critical problem, in both themes", async ({
  page,
}) => {
  await page.goto("/?firstrun=both");
  for (const step of [
    "Welcome to Claudex History",
    "What it keeps",
    "How you open it",
  ]) {
    await expect(page.getByRole("dialog", { name: step })).toBeVisible();
    await expect(page.getByText("Looking for Claude Code")).toHaveCount(0);
    for (const theme of THEMES) {
      await showTheme(page, theme);
      expect(await scan(page), `${step}, ${theme}`).toEqual([]);
    }
    if (step !== "How you open it") {
      await page.getByRole("button", { name: "Continue" }).click();
    }
  }
});

test("Arabic reads right to left and Japanese left to right, neither clipped", async ({
  page,
}) => {
  const transcript = await openSession(page, SCRIPTS_TITLE);
  const arabic = transcript.locator("p", { hasText: /^ملخص:/ });
  const japanese = transcript.locator("p", { hasText: /^要約:/ });
  await expect(arabic).toBeVisible();
  await expect(japanese).toBeVisible();
  const layout = (paragraph: Locator) =>
    paragraph.evaluate((element) => {
      const style = getComputedStyle(element);
      const text = document.createRange();
      text.selectNodeContents(element);
      const glyphs = text.getBoundingClientRect();
      const box = element.getBoundingClientRect();
      return {
        direction: style.direction,
        // How far the text sits from each side of its paragraph.
        fromLeft: glyphs.left - box.left,
        fromRight: box.right - glyphs.right,
        clipped:
          element.scrollHeight > element.clientHeight + 1 ||
          element.scrollWidth > element.clientWidth + 1 ||
          glyphs.height < parseFloat(style.fontSize),
      };
    });
  const right = await layout(arabic);
  expect(right.direction).toBe("rtl");
  expect(right.fromRight).toBeLessThan(2);
  expect(right.clipped).toBe(false);
  const left = await layout(japanese);
  expect(left.direction).toBe("ltr");
  expect(left.fromLeft).toBeLessThan(2);
  expect(left.clipped).toBe(false);
});

/**
 * How the indeterminate progress bar animates and a button eases, on the
 * library as it stands.
 */
async function motion(page: Page) {
  await library(page);
  return page.evaluate(() => {
    const progress = document.createElement("div");
    progress.className = "progress progress--indeterminate";
    progress.innerHTML =
      '<div class="progress__track"><div class="progress__bar"></div></div>';
    document.body.append(progress);
    const bar = progress.querySelector(".progress__bar")!;
    const button = document.createElement("button");
    button.className = "button";
    document.body.append(button);
    return {
      animation: getComputedStyle(bar).animationName,
      transition: getComputedStyle(button).transitionDuration,
    };
  });
}

test.describe("with Reduce Motion on", () => {
  test.use({ reducedMotion: "reduce" });

  test("nothing animates and nothing eases", async ({ page }) => {
    expect(await motion(page)).toEqual({ animation: "none", transition: "0s" });
  });
});

test("without Reduce Motion, the same things move", async ({ page }) => {
  expect(await motion(page)).toEqual({
    animation: "progress-slide",
    transition: "0.12s",
  });
});
