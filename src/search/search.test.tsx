import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { type Backend, BackendContext } from "../bridge";
import type { SearchResults } from "../bridge/generated/SearchResults";
import { createMockBackend, type MockBackend } from "../bridge/mock";
import { NO_CHIPS, parseQuery } from "../bridge/mock-search";
import { AppShell } from "../shell/AppShell";

beforeEach(() => localStorage.clear());
afterEach(cleanup);

const BOTH = "cobalt heron migration";

function renderShell(backend: Backend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <AppShell />
    </BackendContext>,
  );
  return backend;
}

function field(): HTMLInputElement {
  return screen.getByRole("searchbox", { name: "Search" }) as HTMLInputElement;
}

function results() {
  return screen.getByRole("listbox", { name: "Search results" });
}

function groups(): HTMLElement[] {
  return within(results()).getAllByRole("group");
}

async function type(user: ReturnType<typeof userEvent.setup>, text: string) {
  await user.keyboard("{Meta>}k{/Meta}");
  expect(document.activeElement).toBe(field());
  await user.keyboard(text);
}

describe("searching", () => {
  it("focuses with Cmd+K and lists hits from both sources, grouped, matches highlighted", async () => {
    const user = userEvent.setup();
    renderShell();
    await type(user, BOTH);
    await waitFor(() => expect(groups().length).toBeGreaterThanOrEqual(2));
    const badges = groups().map((group) =>
      within(group).getAllByRole("img")[0].getAttribute("aria-label"),
    );
    expect(badges).toContain("Claude Code");
    expect(badges).toContain("Codex");
    const marks = within(groups()[0]).getAllByText(/cobalt|heron/i, {
      selector: "mark",
    });
    expect(marks.length).toBeGreaterThan(0);
    expect(screen.queryByRole("listbox", { name: "Sessions" })).toBeNull();
  });

  it("matches a quoted phrase exactly, and says when nothing matches in the filter", async () => {
    const user = userEvent.setup();
    renderShell();
    await type(user, '"heron cobalt"');
    expect(
      await screen.findByText('No matches for “"heron cobalt"”'),
    ).toBeTruthy();
    expect(screen.getByText(/Nothing in Mine matches it/)).toBeTruthy();

    await user.clear(field());
    await user.keyboard(`"${BOTH}"`);
    await waitFor(() => expect(groups().length).toBeGreaterThanOrEqual(2));
  });

  it("follows the Mine, Headless runs and Everything filter", async () => {
    const user = userEvent.setup();
    renderShell();
    await type(user, "cinnabarferry");
    expect(await screen.findByText(/No matches for/)).toBeTruthy();
    await user.keyboard("{Escape}");
    await user.click(await screen.findByRole("radio", { name: "Everything" }));
    await type(user, "cinnabarferry");
    await waitFor(() => expect(groups()).toHaveLength(1));
  });

  it("lists a hit in a subagent under its parent session", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.click(await screen.findByRole("radio", { name: "Everything" }));
    await type(user, "tamarindbeacon");
    await waitFor(() => expect(groups()).toHaveLength(1));
    expect(groups()[0].textContent).toContain("Fix search ranking");
  });

  it("orders by newest on the switch", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.click(await screen.findByRole("radio", { name: "Everything" }));
    await type(user, "the");
    await waitFor(() => expect(groups().length).toBeGreaterThan(2));
    await user.click(screen.getByRole("radio", { name: "Newest" }));
    await waitFor(() => {
      const times = groups().map(
        (group) => group.querySelector("time")?.getAttribute("dateTime") ?? "",
      );
      expect(times).toEqual([...times].sort().reverse());
    });
  });

  it("moves through hits with the arrows, opens one with Enter, and Esc returns to the list", async () => {
    const user = userEvent.setup();
    renderShell();
    await type(user, BOTH);
    await waitFor(() => expect(groups().length).toBeGreaterThanOrEqual(2));
    const options = () => within(results()).getAllByRole("option");
    expect(options()[0].getAttribute("aria-selected")).toBe("true");
    await user.keyboard("{ArrowDown}");
    expect(options()[1].getAttribute("aria-selected")).toBe("true");
    expect(field().getAttribute("aria-activedescendant")).toBe(options()[1].id);
    await user.keyboard("{ArrowUp}{Enter}");
    const title = groups()[0].querySelector(
      ".search-group__title",
    )!.textContent!;
    expect(
      await screen.findByRole("heading", { level: 2, name: title }),
    ).toBeTruthy();

    await user.click(field());
    await user.keyboard("{Escape}");
    expect(field().value).toBe("");
    expect(
      await screen.findByRole("listbox", { name: "Sessions" }),
    ).toBeTruthy();
  });

  it("marks the results partial while indexing runs", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    renderShell(backend);
    const status = await backend.indexStatus();
    await type(user, BOTH);
    await waitFor(() => expect(groups().length).toBeGreaterThan(0));
    act(() =>
      (backend as MockBackend).emit("indexStatus", {
        ...status,
        running: true,
      }),
    );
    expect(screen.getByText(/results may be incomplete/)).toBeTruthy();
  });

  it("shows only the newest answer when an older one arrives late", async () => {
    const user = userEvent.setup();
    const mock = createMockBackend();
    const answers: ((value: SearchResults | null) => void)[] = [];
    const slow: Backend = {
      ...mock,
      search: (query) =>
        query.text === "cobalt"
          ? new Promise((resolve) => answers.push(resolve))
          : mock.search(query),
    };
    renderShell(slow);
    await type(user, "cobalt");
    await user.keyboard("zzyzx");
    expect(await screen.findByText(/No matches for/)).toBeTruthy();
    // The answer to "cobalt" comes in last, and is not shown.
    const stale = await mock.search({
      text: "cobalt",
      filter: "mine",
      order: "relevance",
      chips: NO_CHIPS,
      includeTools: false,
    });
    act(() => answers.forEach((answer) => answer(stale)));
    expect(screen.getByText(/No matches for/)).toBeTruthy();
  });
});

describe("a search query", () => {
  it("is read as the core reads it", () => {
    expect(parseQuery("cobalt heron")).toEqual([
      { words: ["cobalt"], prefix: false },
      { words: ["heron"], prefix: true },
    ]);
    expect(parseQuery('"cobalt heron" ')).toEqual([
      { words: ["cobalt", "heron"], prefix: false },
    ]);
    expect(parseQuery('say "half')).toEqual([
      { words: ["say"], prefix: false },
      { words: ["half"], prefix: true },
    ]);
    expect(parseQuery(" -- ")).toEqual([]);
  });
});
