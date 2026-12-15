// Opening a search hit on its message (FEAT-P3-002, US-15, D-80, D-81).
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createMockBackend, mockData } from "../bridge/mock";
import { withGenerated } from "../bridge/mock-generate";
import {
  openSession,
  renderShell,
  searchField,
  searchFor,
  stubTranscriptLayout,
} from "../test/shell";

beforeEach(() => {
  localStorage.clear();
  stubTranscriptLayout();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function transcript() {
  return screen.getByRole("region", { name: "Transcript" });
}

/** The match the transcript marks as the one opened on. */
function activeMark(): HTMLElement | null {
  return transcript().querySelector("[data-find-active]");
}

/** Searches for `text`, and waits for hits. */
async function search(user: ReturnType<typeof userEvent.setup>, text: string) {
  await searchFor(user, text);
  await screen.findByRole("listbox", { name: "Search results" });
}

describe("opening a search hit", () => {
  it("lands on its message with the match highlighted", async () => {
    const user = userEvent.setup();
    renderShell();
    await search(user, "cobalt heron migration");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(activeMark()).toBeTruthy());
    expect(activeMark()!.textContent!.toLowerCase()).toBe("cobalt");
  });

  it("lands near the end of a 5,000-message session without rendering it whole", async () => {
    const user = userEvent.setup();
    renderShell(createMockBackend(withGenerated(mockData, "?generated=5000")));
    await search(user, "1249 ranking");
    const results = screen.getByRole("listbox", { name: "Search results" });
    await user.click(within(results).getAllByRole("option")[0]);
    await waitFor(() => expect(activeMark()).toBeTruthy(), { timeout: 3_000 });
    const article = activeMark()!.closest("article")!;
    expect(article.textContent).toContain("Turn 1249");
    expect(transcript().querySelectorAll("article").length).toBeLessThan(100);
  });

  it("opens a hit inside a subagent in its parent, the subagent expanded", async () => {
    const user = userEvent.setup();
    renderShell();
    await search(user, "tamarindbeacon");
    await user.keyboard("{Enter}");
    const nested = await within(transcript()).findByRole(
      "region",
      { name: "Subagent transcript" },
      { timeout: 3_000 },
    );
    await waitFor(() =>
      expect(nested.querySelector("[data-find-active]")).toBeTruthy(),
    );
    expect(
      nested.querySelector("[data-find-active]")!.textContent!.toLowerCase(),
    ).toBe("tamarindbeacon");
  });

  it("opens a hit in the conversation though only the prompts were shown", async () => {
    const user = userEvent.setup();
    renderShell();
    await openSession(user, "Fix search ranking");
    const only = () =>
      within(transcript()).getByRole<HTMLInputElement>("switch", {
        name: "Only my prompts",
      });
    await user.click(only());
    await waitFor(() =>
      expect(transcript().querySelectorAll("article")).toHaveLength(2),
    );

    // What only the agent said, in the session that is open.
    await search(user, "CHANGELOG.md");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(activeMark()).toBeTruthy(), { timeout: 3_000 });
    expect(activeMark()!.closest("article")!.dataset.author).toBe("agent");
    expect(only().checked).toBe(false);
  });

  it("opens a hit in another session in the conversation though the prompts alone were last chosen, and keeps that choice", async () => {
    const user = userEvent.setup();
    renderShell();
    await openSession(user, "Fix search ranking");
    const only = () =>
      within(transcript()).getByRole<HTMLInputElement>("switch", {
        name: "Only my prompts",
      });
    await user.click(only());
    await waitFor(() =>
      expect(transcript().querySelectorAll("article")).toHaveLength(2),
    );

    // What only the agent said, in a session that is not open.
    await search(user, "outline");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(activeMark()).toBeTruthy(), { timeout: 3_000 });
    expect(activeMark()!.closest("article")!.dataset.author).toBe("agent");
    expect(only().checked).toBe(false);

    // The next session opened from the list shows the prompts alone again.
    await user.click(searchField());
    await user.keyboard("{Escape}");
    await openSession(user, "Tune search ranking");
    expect(only().checked).toBe(true);
    const shown = [...transcript().querySelectorAll("article")];
    expect(shown.every((m) => m.dataset.author === "person")).toBe(true);
  });

  it("expands a rewound attempt a hit is inside", async () => {
    const user = userEvent.setup();
    renderShell();
    await search(user, "juniperanvil");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(activeMark()).toBeTruthy(), { timeout: 3_000 });
    expect(activeMark()!.textContent!.toLowerCase()).toBe("juniperanvil");
  });

  it("moves to another hit in the same session without reading it again, and clearing the search unmarks it", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const details = vi.spyOn(backend, "sessionDetail");
    renderShell(backend);
    await search(user, "cobalt heron migration");
    const results = screen.getByRole("listbox", { name: "Search results" });
    const group = within(results)
      .getAllByRole("group")
      .find((element) => element.textContent?.includes("Fix search ranking"))!;
    const [first, second] = within(group).getAllByRole("option");
    await user.click(first);
    await waitFor(() => expect(activeMark()).toBeTruthy());
    const firstArticle = activeMark()!.closest("article");
    const reads = details.mock.calls.length;

    await user.click(second);
    await waitFor(() =>
      expect(activeMark()?.closest("article")).not.toBe(firstArticle),
    );
    expect(details.mock.calls.length).toBe(reads);

    await user.click(searchField());
    await user.keyboard("{Escape}");
    await waitFor(() => expect(activeMark()).toBeNull());
  });
});
