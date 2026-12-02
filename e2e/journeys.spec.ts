// The four interface journeys (TEST-P5-001, PRD §9, D-68), run in Chromium
// against the mock backend. Every session, phrase and secret they use is the
// fixture corpus's (D-98), read from what fixtures/build.ts wrote.
import { expect, type Locator, type Page, test } from "@playwright/test";

import EXPECTED from "../fixtures/expected.json" with { type: "json" };
import RULES from "../src-tauri/src/export/secrets.json" with { type: "json" };

/** The fixture session `key`, as fixtures/expected.json describes it. */
function fixture(key: string) {
  const session = EXPECTED.sessions.find((entry) => entry.key === key);
  if (!session) throw new Error(`No fixture session ${key}`);
  return session;
}

/** The title of the fixture session `key`. */
function titleOf(key: string): string {
  const title = fixture(key).title;
  if (!title) throw new Error(`The fixture session ${key} has no title`);
  return title;
}

/** The phrase both sources said, in cc-main and cx-cli-main. */
const PHRASE = EXPECTED.markers.bothSources;
/** The word of it a hit opens on, as the transcript marks it. */
const WORD = PHRASE.split(" ")[0];
const MAIN = fixture("cc-main");
const MAIN_TITLE = titleOf("cc-main");
/** The subagent cc-main started first. */
const AGENT = fixture("cc-main/agent-1");
const SECRETS_TITLE = titleOf(EXPECTED.secrets.session);

/** The main window's transcript pane. */
function transcriptOf(page: Page): Locator {
  return page.getByRole("region", { name: "Transcript" });
}

/**
 * The match a search hit opened the transcript on: the one it scrolls to
 * and marks apart from the rest (US-15).
 */
function openedMatch(transcript: Locator): Locator {
  return transcript.locator("mark[data-find-active]");
}

/** The message `inner` is in: the nearest one holding it. */
function messageOf(inner: Locator): Locator {
  return inner.locator("xpath=ancestor::article[1]");
}

test("1. search, open a hit, and see the message highlighted", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("searchbox", { name: "Search" }).fill(PHRASE);
  const results = page.getByRole("listbox", { name: "Search results" });
  await results
    .getByRole("group", { name: MAIN_TITLE })
    .getByRole("option")
    .first()
    .click();

  const transcript = transcriptOf(page);
  await expect(
    transcript.getByRole("heading", { level: 2, name: MAIN_TITLE }),
  ).toBeVisible();
  const match = openedMatch(transcript);
  await expect(match).toHaveText(WORD, { ignoreCase: true });
  await expect(match).toBeInViewport();
  await expect(messageOf(match)).toContainText(PHRASE, { ignoreCase: true });
});

test("2. open a project timeline, open a session, expand a tool call and a subagent", async ({
  page,
}) => {
  await page.goto("/");
  const projects = page
    .getByRole("navigation", { name: "Sidebar" })
    .getByRole("list", { name: "Projects" });
  await projects.getByRole("button", { name: MAIN.project }).click();
  await expect(
    page.getByRole("heading", { level: 2, name: MAIN.project }),
  ).toBeVisible();
  await page
    .getByRole("region", { name: "Timeline" })
    .getByRole("button", { name: MAIN_TITLE })
    .click();

  const transcript = transcriptOf(page);
  await expect(
    transcript.getByRole("heading", { level: 2, name: MAIN_TITLE }),
  ).toBeVisible();
  const messages = transcript.getByLabel("Messages");

  // A tool call opens in place to its input and output.
  const read = messages.getByRole("button", {
    name: `Read ${MAIN.startFolder}/src/search/rank.ts`,
  });
  await read.click();
  await expect(read).toHaveAttribute("aria-expanded", "true");
  const call = messageOf(read);
  await expect(call.getByRole("heading", { name: "Input" })).toBeVisible();
  await expect(call.getByRole("heading", { name: "Output" })).toBeVisible();

  // A subagent opens in place to its own transcript.
  const spawn = messages.getByRole("button", {
    name: `Agent · ${AGENT.label} · ${AGENT.messageCount} messages`,
    exact: true,
  });
  await spawn.click();
  await expect(spawn).toHaveAttribute("aria-expanded", "true");
  const nested = messageOf(spawn).getByRole("region", {
    name: "Subagent transcript",
  });
  await expect(nested.getByRole("article")).toHaveCount(AGENT.messageCount);
  await expect(nested).toContainText(EXPECTED.markers.subagentOnly);
});

test("3. search from the quick-search panel and open the hit", async ({
  context,
  page,
}) => {
  // The main window is open, and the panel is a window of its own.
  await page.goto("/");
  await expect(page.getByRole("listbox", { name: "Sessions" })).toBeVisible();
  const panel = await context.newPage();
  await panel.goto("/#panel");

  const quick = panel.getByRole("dialog", { name: "Quick search" });
  const field = quick.getByRole("searchbox", { name: "Search" });
  await field.fill(PHRASE);
  const best = quick
    .getByRole("listbox", { name: "Quick search results" })
    .getByRole("option", { selected: true });
  await expect(best).toBeVisible();
  await field.press("Enter");

  // The main window opens the session the panel chose, on the hit's
  // message, highlighted.
  const transcript = transcriptOf(page);
  const title = transcript.getByRole("heading", { level: 2 });
  await expect(title).toHaveText(/\S/);
  const opened = (await title.textContent())?.trim() ?? "";
  await expect(best).toContainText(opened);
  const match = openedMatch(transcript);
  await expect(match).toHaveText(WORD, { ignoreCase: true });
  await expect(match).toBeInViewport();
});

test("4. export a session with masking on and see the placeholder in the Markdown", async ({
  context,
  page,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/");
  await page
    .getByRole("listbox", { name: "Sessions" })
    .getByRole("option", { name: SECRETS_TITLE })
    .click();
  const transcript = transcriptOf(page);
  await expect(
    transcript.getByRole("heading", { level: 2, name: SECRETS_TITLE }),
  ).toBeVisible();

  await transcript.getByRole("button", { name: "Export…" }).click();
  const dialog = page.getByRole("dialog", { name: "Export as Markdown" });
  // Masking is on each time the dialog opens (NFR-13).
  await expect(
    dialog.getByRole("switch", { name: "Mask secrets" }),
  ).toBeChecked();
  await dialog.getByRole("button", { name: "Copy" }).click();
  await expect(
    dialog.getByText("Copied the session to the clipboard."),
  ).toBeVisible();

  const markdown = await page.evaluate(() => navigator.clipboard.readText());
  expect(markdown).toContain(`# ${SECRETS_TITLE}`);
  expect(markdown).toContain(`DB_PASSWORD=${RULES.placeholder}`);
  for (const [format, secret] of Object.entries(EXPECTED.secrets.planted)) {
    expect(markdown, format).not.toContain(secret);
  }
});
