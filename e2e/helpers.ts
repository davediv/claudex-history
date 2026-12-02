// What the journeys and the accessibility scans share: the fixture corpus's
// sessions as fixtures/build.ts described them (D-98), the library, the
// transcript pane, ways to open a session and a sidebar item, and an
// automated scan of the page as it stands.
import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page } from "@playwright/test";

import EXPECTED from "../fixtures/expected.json" with { type: "json" };

/** The fixture session `key`, as fixtures/expected.json describes it. */
export function fixture(key: string) {
  const session = EXPECTED.sessions.find((entry) => entry.key === key);
  if (!session) throw new Error(`No fixture session ${key}`);
  return session;
}

/** The title of the fixture session `key`. */
export function titleOf(key: string): string {
  const title = fixture(key).title;
  if (!title) throw new Error(`The fixture session ${key} has no title`);
  return title;
}

/** The main window's transcript pane. */
export function transcriptOf(page: Page): Locator {
  return page.getByRole("region", { name: "Transcript" });
}

/**
 * Opens the main window at `path` and returns its list of sessions, once it
 * has rows.
 */
export async function library(page: Page, path = "/"): Promise<Locator> {
  await page.goto(path);
  const list = page.getByRole("listbox", { name: "Sessions" });
  await expect(list.getByRole("option").first()).toBeVisible();
  return list;
}

/**
 * Opens the main window at `path`, and the session titled `title` from its
 * list; returns the transcript pane, once it shows the session's messages.
 */
export async function openSession(
  page: Page,
  title: string,
  path = "/",
): Promise<Locator> {
  const list = await library(page, path);
  await list.getByRole("option", { name: title }).first().click();
  const transcript = transcriptOf(page);
  await expect(
    transcript.getByRole("heading", { level: 2, name: title }),
  ).toBeVisible();
  await expect(transcript.locator("article").first()).toBeVisible();
  return transcript;
}

/** Goes to the sidebar's item labelled `name`, such as a project. */
export async function openSidebarItem(page: Page, name: string): Promise<void> {
  await page
    .getByRole("navigation", { name: "Sidebar" })
    .getByRole("button")
    .filter({ has: page.locator(".sidebar__label", { hasText: name }) })
    .first()
    .click();
}

/**
 * The serious and critical problems an automated scan finds against WCAG
 * 2.2 A and AA, contrast included, each as its rule, where, and why.
 */
export async function scan(page: Page): Promise<string[]> {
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
