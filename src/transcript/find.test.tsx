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
import { createMockBackend } from "../bridge/mock";
import { generateSession } from "../bridge/mock-generate";
import { occurrences, splitAtMatches } from "./find";
import { Transcript } from "./Transcript";

/** The heights jsdom does not lay out: the viewport's, or a message's. */
function height(this: HTMLElement): number {
  return this.classList.contains("transcript__scroller") ? 800 : 60;
}

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
    height,
  );
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(
    height,
  );
  // The scroller can scroll as far as its rows are tall.
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(
    function (this: HTMLElement) {
      const rows = this.firstElementChild as HTMLElement | null;
      return parseInt(rows?.style.height ?? "", 10) || 0;
    },
  );
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(600);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(600);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const MAIN = "c1a0de00-0000-4000-8000-000000000001";
const CONTEXT = "c1a0de00-0000-4000-8000-000000000002";

function renderTranscript(id: string, backend: Backend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <Transcript source="claudeCode" id={id} />
    </BackendContext>,
  );
}

async function openFind(user: ReturnType<typeof userEvent.setup>) {
  await waitFor(() =>
    expect(screen.queryAllByRole("article").length).toBeGreaterThan(0),
  );
  await user.keyboard("{Meta>}f{/Meta}");
  return screen.getByRole("searchbox", { name: "Find in transcript" });
}

function count(): string {
  return (
    within(screen.getByRole("search")).getByRole("status").textContent ?? ""
  );
}

function current(): HTMLElement | null {
  return screen
    .getByLabelText("Messages")
    .querySelector<HTMLElement>("[data-find-active]");
}

describe("find within a transcript", () => {
  it("opens with Cmd+F and closes with Esc, giving the transcript focus back", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    const input = await openFind(user);
    expect(document.activeElement).toBe(input);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("search")).toBeNull();
    expect(document.activeElement).toBe(screen.getByLabelText("Messages"));
  });

  it("matches without regard to case and says which match of how many", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await user.type(await openFind(user), "COBALT HERON");
    await waitFor(() => expect(count()).toBe("1 of 2"));
    await waitFor(() =>
      expect(current()?.textContent?.toLowerCase()).toBe("cobalt heron"),
    );
  });

  it("steps forward with Enter and back with Shift+Enter, moving the highlight", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await user.type(await openFind(user), "cobalt heron");
    await waitFor(() => expect(count()).toBe("1 of 2"));
    await waitFor(() => expect(current()).toBeTruthy());
    const first = current()!.closest("article");

    await user.keyboard("{Enter}");
    expect(count()).toBe("2 of 2");
    await waitFor(() => expect(current()?.closest("article")).not.toBe(first));

    await user.keyboard("{Shift>}{Enter}{/Shift}");
    expect(count()).toBe("1 of 2");
    await waitFor(() => expect(current()?.closest("article")).toBe(first));

    await user.keyboard("{Shift>}{Enter}{/Shift}");
    expect(count()).toBe("2 of 2");
  });

  it("opens the chip a match is behind when stepped to", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    const bash = await screen.findByRole("button", {
      name: /^Bash bun test --reporter=verbose/,
    });
    expect(bash.getAttribute("aria-expanded")).toBe("false");
    await user.type(await openFind(user), "obsidianwombat");
    await waitFor(() => expect(count()).toMatch(/^1 of \d+$/));
    await waitFor(() => expect(current()?.textContent).toBe("obsidianwombat"));
    const chip = current()!
      .closest("article")!
      .querySelector("button[aria-expanded]");
    expect(chip?.getAttribute("aria-expanded")).toBe("true");
  });

  it("counts and reaches a match far outside the rendered messages", async () => {
    const user = userEvent.setup();
    const long = generateSession(5_000);
    renderTranscript(
      long.row.id,
      createMockBackend({
        library: [long.row],
        transcripts: { [`claudeCode:${long.row.id}`]: long.transcript },
      }),
    );
    await waitFor(() =>
      expect(screen.queryAllByRole("article").length).toBeGreaterThan(0),
    );
    expect(screen.queryByText("Turn 1249: run the ranking tests")).toBeNull();
    // jsdom does not scroll by itself: follow the virtualizer's request.
    const scroller = screen.getByLabelText("Messages");
    scroller.scrollTo = ((options: ScrollToOptions) => {
      scroller.scrollTop = options.top ?? 0;
      fireEvent.scroll(scroller);
    }) as typeof scroller.scrollTo;

    await user.type(await openFind(user), "turn 1249:");
    await waitFor(() => expect(count()).toBe("1 of 2"));
    await waitFor(() => expect(current()?.textContent).toBe("Turn 1249:"), {
      timeout: 3_000,
    });
  });

  it("searches context only while Show context is on", async () => {
    const user = userEvent.setup();
    renderTranscript(CONTEXT);
    await user.type(await openFind(user), "system-reminder");
    await waitFor(() => expect(count()).toBe("No matches"));
    await user.click(screen.getByRole("switch", { name: "Show context" }));
    await waitFor(() => expect(count()).toMatch(/^1 of [1-9]\d*$/));
  });
});

describe("matching", () => {
  it("counts and splits at every match, ignoring case", () => {
    expect(occurrences("Rank, rank, RANK", "rank")).toBe(3);
    expect(occurrences("ranking", "")).toBe(0);
    expect(splitAtMatches("a Rank b", "rank")).toEqual([
      { text: "a ", match: false, nth: -1 },
      { text: "Rank", match: true, nth: 0 },
      { text: " b", match: false, nth: -1 },
    ]);
  });
});
