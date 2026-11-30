// Opening a search hit on its message (FEAT-P3-002, US-15, D-80, D-81).
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Backend, BackendContext } from "../bridge";
import { createMockBackend, mockData } from "../bridge/mock";
import { withGenerated } from "../bridge/mock-generate";
import { AppShell } from "../shell/AppShell";

/** Heights jsdom does not lay out, so the transcript's rows render. */
function height(this: HTMLElement): number {
  return this.classList.contains("transcript__scroller") ? 800 : 60;
}

beforeEach(() => {
  localStorage.clear();
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
    height,
  );
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(
    height,
  );
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(600);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(600);
  // jsdom lays nothing out: a scroller is as tall as the rows it holds.
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(
    function (this: HTMLElement) {
      const rows = this.firstElementChild as HTMLElement | null;
      return parseInt(rows?.style.height ?? "", 10) || 0;
    },
  );
  // jsdom does not scroll by itself: follow the virtualizer's requests.
  HTMLElement.prototype.scrollTo = function (
    this: HTMLElement,
    options?: ScrollToOptions | number,
  ) {
    if (typeof options === "object") this.scrollTop = options.top ?? 0;
    fireEvent.scroll(this);
  } as typeof HTMLElement.prototype.scrollTo;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function renderShell(backend: Backend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <AppShell />
    </BackendContext>,
  );
  return backend;
}

function transcript() {
  return screen.getByRole("region", { name: "Transcript" });
}

/** The match the transcript marks as the one opened on. */
function activeMark(): HTMLElement | null {
  return transcript().querySelector("[data-find-active]");
}

async function search(user: ReturnType<typeof userEvent.setup>, text: string) {
  await user.keyboard("{Meta>}k{/Meta}");
  await user.keyboard(text);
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

    await user.click(screen.getByRole("searchbox", { name: "Search" }));
    await user.keyboard("{Escape}");
    await waitFor(() => expect(activeMark()).toBeNull());
  });
});
