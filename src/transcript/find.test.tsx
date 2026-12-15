import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Backend, sessionKey } from "../bridge";
import { createMockBackend } from "../bridge/mock";
import { generateSession } from "../bridge/mock-generate";
import { occurrences } from "../bridge/messages";
import { renderOn, stubTranscriptLayout } from "../test/shell";
import { splitAtMatches } from "./find";
import { Transcript } from "./Transcript";

beforeEach(() => {
  // The prompts switch is remembered between sessions.
  localStorage.clear();
  stubTranscriptLayout();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const MAIN = "c1a0de00-0000-4000-8000-000000000001";
const CONTEXT = "c1a0de00-0000-4000-8000-000000000002";
const LARGE = "c1a0de00-0000-4000-8000-000000000008";

function renderTranscript(id: string, backend?: Backend) {
  renderOn(<Transcript source="claudeCode" id={id} />, backend);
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
        transcripts: { [sessionKey(long.row)]: long.transcript },
      }),
    );
    await waitFor(() =>
      expect(screen.queryAllByRole("article").length).toBeGreaterThan(0),
    );
    expect(screen.queryByText("Turn 1249: run the ranking tests")).toBeNull();

    await user.type(await openFind(user), "turn 1249:");
    await waitFor(() => expect(count()).toBe("1 of 2"));
    await waitFor(() => expect(current()?.textContent).toBe("Turn 1249:"), {
      timeout: 3_000,
    });
  });

  it("searches the prompts alone while only they are shown", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await user.type(await openFind(user), "ordering");
    await waitFor(() => expect(count()).toMatch(/^1 of [3-9]$/));
    await user.click(screen.getByRole("switch", { name: "Only my prompts" }));
    await waitFor(() => expect(count()).toBe("1 of 2"));
    await waitFor(() =>
      expect(current()?.closest("article")?.dataset.author).toBe("person"),
    );
  });

  it("closes when a prompt it found is shown in the conversation", async () => {
    const user = userEvent.setup();
    const long = generateSession(5_000);
    renderTranscript(
      long.row.id,
      createMockBackend({
        library: [long.row],
        transcripts: { [sessionKey(long.row)]: long.transcript },
      }),
    );
    const only = screen.getByRole("switch", { name: "Only my prompts" });
    await user.click(only);
    await user.type(await openFind(user), "turn 900:");
    await waitFor(() => expect(count()).toBe("1 of 1"));
    await waitFor(() => expect(current()).toBeTruthy(), { timeout: 3_000 });

    await user.click(
      within(current()!.closest("article")!).getByRole("button", {
        name: "Show in conversation",
      }),
    );
    expect(screen.queryByRole("search")).toBeNull();
    await waitFor(
      () => {
        const shown = screen.queryAllByRole("article");
        expect(shown.some((m) => m.dataset.author === "agent")).toBe(true);
        expect(
          shown.some((m) => m.textContent?.includes("Turn 900: run")),
        ).toBe(true);
      },
      { timeout: 3_000 },
    );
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

describe("find's marks", () => {
  it("marks a match that runs through highlighted code", async () => {
    const user = userEvent.setup();
    const short = generateSession(8);
    renderTranscript(
      short.row.id,
      createMockBackend({
        library: [short.row],
        transcripts: { [sessionKey(short.row)]: short.transcript },
      }),
    );
    await user.type(await openFind(user), "const turn = 0");
    await waitFor(() => expect(count()).toBe("1 of 1"));
    // highlight.js splits the line into token spans: the match is marked
    // piece by piece, every piece current.
    await waitFor(() =>
      expect(
        [
          ...screen
            .getByLabelText("Messages")
            .querySelectorAll("pre [data-find-active]"),
        ]
          .map((mark) => mark.textContent)
          .join(""),
      ).toBe("const turn = 0"),
    );
  });

  it("shows a spawning call's task, so a match in it is marked", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await user.type(await openFind(user), "every caller of rank");
    await waitFor(() => expect(count()).toMatch(/^1 of \d+$/));
    await waitFor(() =>
      expect(current()?.textContent?.toLowerCase()).toBe(
        "every caller of rank",
      ),
    );
  });

  it("does not load a cut output whole for a match already shown", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const whole = vi.spyOn(backend, "transcriptMessage");
    renderTranscript(LARGE, backend);
    await user.type(await openFind(user), "step 000002 ok");
    await waitFor(() => expect(current()?.textContent).toBe("step 000002 ok"));
    expect(screen.getByText(/Showing the first 16,384 of/)).toBeTruthy();
    expect(whole).not.toHaveBeenCalled();
  });

  it("says when finding failed, not that nothing matched", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    backend.fail("transcriptFind", "The library is busy.");
    renderTranscript(MAIN, backend);
    await user.type(await openFind(user), "rank");
    await waitFor(() => expect(count()).toBe("Find failed"));
    expect(within(screen.getByRole("search")).getByRole("status").title).toBe(
      "The library is busy.",
    );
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
