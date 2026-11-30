// Searching tool output and thinking on a switch (FEAT-P3-003, US-16, D-34).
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

import { BackendContext } from "../bridge";
import { createMockBackend } from "../bridge/mock";
import { AppShell } from "../shell/AppShell";

const TOOL_OUTPUT_ONLY = "obsidianwombat";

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
  HTMLElement.prototype.scrollTo = function (this: HTMLElement) {
    fireEvent.scroll(this);
  } as typeof HTMLElement.prototype.scrollTo;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function renderShell() {
  render(
    <BackendContext value={createMockBackend()}>
      <AppShell />
    </BackendContext>,
  );
}

function toolsSwitch(): HTMLInputElement {
  return screen.getByRole("switch", {
    name: "Tools & thinking",
  }) as HTMLInputElement;
}

async function search(user: ReturnType<typeof userEvent.setup>, text: string) {
  await screen.findByText("Fix search ranking");
  await user.keyboard("{Meta>}k{/Meta}");
  await user.keyboard(text);
}

describe("the tools and thinking switch", () => {
  it("is off by default, and finds tool output only when on, labelled with its kind", async () => {
    const user = userEvent.setup();
    renderShell();
    await search(user, TOOL_OUTPUT_ONLY);
    expect(await screen.findByText(/No matches for/)).toBeTruthy();
    expect(toolsSwitch().checked).toBe(false);

    await user.click(toolsSwitch());
    const results = await screen.findByRole("listbox", {
      name: "Search results",
    });
    const hits = within(results).getAllByRole("option");
    expect(hits).toHaveLength(1);
    expect(hits[0].textContent).toContain("Tool output");
  });

  it("opens such a hit with its chip expanded and the match highlighted", async () => {
    const user = userEvent.setup();
    renderShell();
    await search(user, TOOL_OUTPUT_ONLY);
    await user.click(
      await screen.findByRole("switch", { name: "Tools & thinking" }),
    );
    await screen.findByRole("listbox", { name: "Search results" });
    await user.click(screen.getByRole("searchbox", { name: "Search" }));
    await user.keyboard("{Enter}");
    const transcript = screen.getByRole("region", { name: "Transcript" });
    await waitFor(
      () =>
        expect(
          transcript
            .querySelector("[data-find-active]")
            ?.textContent?.toLowerCase(),
        ).toBe(TOOL_OUTPUT_ONLY),
      { timeout: 3_000 },
    );
    // The match is inside the call's chip, which opened for it.
    const active = transcript.querySelector("[data-find-active]")!;
    expect(active.closest(".tool-detail")).toBeTruthy();
  });

  it("stays as set while the app runs, and works within the filter", async () => {
    const user = userEvent.setup();
    renderShell();
    await search(user, TOOL_OUTPUT_ONLY);
    await user.click(
      await screen.findByRole("switch", { name: "Tools & thinking" }),
    );
    await screen.findByRole("listbox", { name: "Search results" });

    // Esc in the field clears the search; the switch keeps its state.
    await user.click(screen.getByRole("searchbox", { name: "Search" }));
    await user.keyboard("{Escape}");
    await user.click(
      await screen.findByRole("radio", { name: "Headless runs" }),
    );
    await user.keyboard("{Meta>}k{/Meta}");
    await user.keyboard(TOOL_OUTPUT_ONLY);
    expect(toolsSwitch().checked).toBe(true);
    expect(await screen.findByText(/No matches for/)).toBeTruthy();
  });
});
