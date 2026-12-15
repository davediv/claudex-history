import {
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Backend, BridgeError, sessionKey } from "../bridge";
import { createMockBackend, mockData } from "../bridge/mock";
import { generateSession } from "../bridge/mock-generate";
import { renderOn, stubTranscriptLayout } from "../test/shell";
import { Transcript } from "./Transcript";

/** The viewport's height jsdom lacks, which a test can raise. */
const VIEWPORT = 800;
let viewport = VIEWPORT;

beforeEach(() => {
  // The prompts switch is remembered between sessions.
  localStorage.clear();
  stubTranscriptLayout({ viewport: () => viewport });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  viewport = VIEWPORT;
});

const MAIN = "c1a0de00-0000-4000-8000-000000000001";
const CONTEXT = "c1a0de00-0000-4000-8000-000000000002";
const MULTIFOLDER = "c1a0de00-0000-4000-8000-000000000004";
const REWIND = "c1a0de00-0000-4000-8000-000000000003";
const ROBUST = "c1a0de00-0000-4000-8000-000000000007";
const LARGE = "c1a0de00-0000-4000-8000-000000000008";
const CODEX_MAIN = "c0de0000-0000-7000-8000-000000000001";

function renderTranscript(
  id: string,
  backend?: Backend,
  source = "claudeCode",
  openedAt?: number,
) {
  return renderOn(
    <Transcript source={source} id={id} openedAt={openedAt} />,
    backend,
  );
}

function messages(): HTMLElement[] {
  return screen.queryAllByRole("article");
}

async function untilShown(): Promise<HTMLElement[]> {
  await waitFor(() => expect(messages().length).toBeGreaterThan(0));
  return messages();
}

describe("a transcript", () => {
  it("says when a session could not be read again, and shows what it held", async () => {
    const backend = createMockBackend();
    const detail = backend.sessionDetail.bind(backend);
    backend.sessionDetail = async (source, id) => ({
      ...(await detail(source, id)),
      readProblem: "Its archive copy could not be read: unexpected end.",
    });
    renderTranscript(MAIN, backend);
    expect(
      await screen.findByText("This session could not be read again"),
    ).toBeTruthy();
    expect(
      screen.getByText(/Its archive copy could not be read: unexpected end\./),
    ).toBeTruthy();
    expect((await untilShown()).length).toBeGreaterThan(0);
  });

  it("marks a session whose source was deleted in its header", async () => {
    const library = mockData.library.map((row) =>
      row.id === MAIN ? { ...row, state: "sourceDeleted" as const } : row,
    );
    renderTranscript(MAIN, createMockBackend({ library }));
    await screen.findByRole("heading", {
      level: 2,
      name: "Fix search ranking",
    });
    expect(
      within(screen.getByRole("banner")).getByText("Source deleted"),
    ).toBeTruthy();
    await untilShown();
  });

  it("shows the person and the agent in recorded order, under a header naming the session", async () => {
    renderTranscript(MAIN);
    expect(
      await screen.findByRole("heading", {
        level: 2,
        name: "Fix search ranking",
      }),
    ).toBeTruthy();
    const header = screen.getByRole("banner");
    expect(header.textContent).toContain("quartz-app");
    expect(header.textContent).toContain("main");
    expect(header.textContent).toContain("claude-opus-4-5-20251101");
    expect(
      within(header).getByRole("img", { name: "Claude Code" }),
    ).toBeTruthy();

    const shown = await untilShown();
    expect(shown).toHaveLength(14);
    expect(shown[0].getAttribute("aria-label")).toMatch(/^You, \d\d:\d\d$/);
    expect(within(shown[0]).getByRole("heading", { name: "You" })).toBeTruthy();
    expect(
      shown.some((message) =>
        message.getAttribute("aria-label")?.startsWith("Claude"),
      ),
    ).toBe(true);
    const times = shown.map(
      (message) =>
        message.querySelector("time")?.getAttribute("dateTime") ?? "",
    );
    expect(times).toEqual([...times].sort());
  });

  it("names a Codex session's agent Codex", async () => {
    renderTranscript(CODEX_MAIN, createMockBackend(), "codex");
    const shown = await untilShown();
    expect(
      shown.some((message) =>
        message.getAttribute("aria-label")?.startsWith("Codex"),
      ),
    ).toBe(true);
  });

  it("renders Markdown, highlighted code and inline images", async () => {
    renderTranscript(MULTIFOLDER);
    await untilShown();
    const transcript = screen.getByLabelText("Messages");
    expect(transcript.querySelector(".markdown table th")).toBeTruthy();
    expect(
      transcript.querySelector(".markdown h1, .markdown h2, .markdown h3"),
    ).toBeTruthy();
    expect(transcript.querySelector(".markdown li")).toBeTruthy();
    expect(transcript.querySelector(".markdown a[href]")).toBeTruthy();
    expect(transcript.querySelector(".markdown :not(pre) > code")).toBeTruthy();
    const code = transcript.querySelector("pre code");
    expect(code?.className).toMatch(/language-/);
    expect(code?.querySelector("[class^=hljs-]")).toBeTruthy();

    cleanup();
    renderTranscript(MAIN);
    await untilShown();
    const image = screen
      .getByLabelText("Messages")
      .querySelector<HTMLImageElement>("img.session-image");
    expect(image?.src).toMatch(/^data:image\/png;base64,/);
  });

  it("shows tool calls and thinking as one-line chips, closed at first", async () => {
    renderTranscript(MAIN);
    await untilShown();
    const transcript = screen.getByLabelText("Messages");
    const chips = [...transcript.querySelectorAll(".chip")];
    expect(chips.some((chip) => chip.textContent === "Thinking")).toBe(true);
    const tools = chips.filter((chip) => chip.querySelector(".chip__tool"));
    expect(tools.length).toBeGreaterThan(3);
    for (const chip of chips) {
      expect(
        chip.querySelector(".chip__tool")?.textContent ?? "x",
      ).toBeTruthy();
      expect(chip.getAttribute("aria-expanded")).toBe("false");
    }
    expect(
      tools.some((chip) => chip.querySelector(".chip__target")?.textContent),
    ).toBe(true);
    expect(transcript.querySelector(".tool-detail, .thinking")).toBeNull();
  });

  it("shows no injected context until asked, only the compaction marker", async () => {
    renderTranscript(CONTEXT);
    const shown = await untilShown();
    // cc-context: 3 from the person, 6 from the agent and the compaction
    // marker; its 7 injected messages wait for "Show context".
    expect(shown).toHaveLength(10);
    expect(
      shown.filter((message) => message.dataset.author === "context"),
    ).toHaveLength(1);
    expect(screen.getByLabelText("Messages").textContent).not.toContain(
      "<system-reminder>",
    );
  });

  it("shows raw HTML as text and never runs it", async () => {
    renderTranscript(MULTIFOLDER);
    await untilShown();
    const transcript = screen.getByLabelText("Messages");
    expect(transcript.textContent).toContain(
      '<script>alert("fixture")</script>',
    );
    expect(transcript.textContent).toContain(
      '<img src="x" onerror="alert(1)">',
    );
    expect(transcript.querySelector("script")).toBeNull();
    expect(transcript.querySelector("[onerror]")).toBeNull();
  });

  it("does not fetch a remote image and opens a link only when clicked", async () => {
    const backend = createMockBackend();
    const openUrl = vi.spyOn(backend, "openUrl").mockResolvedValue();
    renderTranscript(MULTIFOLDER, backend);
    await untilShown();
    const transcript = screen.getByLabelText("Messages");
    const images = [...transcript.querySelectorAll("img")];
    expect(images.every((image) => image.src.startsWith("data:"))).toBe(true);
    const placeholder = transcript.querySelector(".remote-image");
    expect(placeholder?.textContent).toContain(
      "https://example.com/fixtures/release-diagram.png",
    );

    expect(openUrl).not.toHaveBeenCalled();
    const link =
      transcript.querySelector<HTMLAnchorElement>(".markdown a[href]")!;
    await userEvent.click(link);
    expect(openUrl).toHaveBeenCalledWith(link.getAttribute("href"));
  });

  it("mounts a bounded number of messages of a 5,000-message session, scrolling both ways", async () => {
    const long = generateSession(5_000);
    const backend = createMockBackend({
      library: [long.row],
      transcripts: { [sessionKey(long.row)]: long.transcript },
    });
    renderTranscript(long.row.id, backend);
    await untilShown();
    expect(messages().length).toBeLessThan(40);

    // To the end: past every message, measured or still estimated.
    const scroller = screen.getByLabelText("Messages");
    const rows = scroller.firstElementChild as HTMLElement;
    scroller.scrollTop = parseInt(rows.style.height, 10);
    fireEvent.scroll(scroller);
    await screen.findByText("Turn 1249 passed.");
    expect(messages().length).toBeLessThan(40);

    scroller.scrollTop = 0;
    fireEvent.scroll(scroller);
    await screen.findByText("Turn 0: run the ranking tests");
    expect(messages().length).toBeLessThan(40);
  });

  it("shows it is loading, then fails with a retry that loads it", async () => {
    const mock = createMockBackend();
    let failing = true;
    let answer: () => void = () => undefined;
    const answered = new Promise<void>((resolve) => (answer = resolve));
    const backend: Backend = {
      ...mock,
      async transcriptPage(...args) {
        await answered;
        if (failing) {
          throw new BridgeError("transcript_page", "The library is busy.");
        }
        return mock.transcriptPage(...args);
      },
    };
    renderTranscript(MAIN, backend);
    expect(
      screen.getByRole("progressbar", { name: "Loading transcript…" }),
    ).toBeTruthy();

    answer();
    expect(
      await screen.findByText("The transcript could not be loaded"),
    ).toBeTruthy();
    expect(screen.getByText("The library is busy.")).toBeTruthy();

    failing = false;
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await untilShown()).toHaveLength(14);
  });

  it("logs how long it took to show its first content", async () => {
    const info = vi.spyOn(console, "info").mockImplementation(() => undefined);
    renderTranscript(
      MAIN,
      createMockBackend(),
      "claudeCode",
      performance.now(),
    );
    await untilShown();
    expect(info).toHaveBeenCalledWith(
      expect.stringMatching(
        /^Claudex History: transcript first content in \d+ ms$/,
      ),
    );
  });
});

/** The chip whose accessible name starts with `name`. */
function chip(name: string | RegExp): HTMLElement {
  return within(screen.getByLabelText("Messages")).getByRole("button", {
    name: typeof name === "string" ? new RegExp(`^${escape(name)}`) : name,
  });
}

function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&");
}

/** What the chip `button` opened, in its message. */
function detailOf(button: HTMLElement): HTMLElement | null {
  return button
    .closest("article")!
    .querySelector<HTMLElement>(".tool-detail, .thinking");
}

describe("a transcript's chips", () => {
  it("open a tool call in place to its input and output, by click, Enter and Space", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await untilShown();
    const read = chip(
      "Read /tmp/claudex-fixtures/quartz-app/src/search/rank.ts",
    );
    await user.click(read);
    expect(read.getAttribute("aria-expanded")).toBe("true");
    const detail = detailOf(read)!;
    expect(within(detail).getByRole("heading", { name: "Input" })).toBeTruthy();
    expect(detail.textContent).toContain('"file_path"');
    expect(
      within(detail).getByRole("heading", { name: "Output" }),
    ).toBeTruthy();
    await user.click(read);
    expect(read.getAttribute("aria-expanded")).toBe("false");
    expect(detailOf(read)).toBeNull();

    read.focus();
    await user.keyboard("{Enter}");
    expect(read.getAttribute("aria-expanded")).toBe("true");
    await user.keyboard(" ");
    expect(read.getAttribute("aria-expanded")).toBe("false");
  });

  it("show a file edit from either source as a diff, with its line counts on the chip", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await untilShown();
    const edit = chip(/^Edit .* 3 lines added, 1 removed$/);
    expect(edit.textContent).toContain("+3");
    expect(edit.textContent).toContain("−1");
    await user.click(edit);
    const diff = detailOf(edit)!;
    expect(diff.querySelectorAll(".diff__line--added")).toHaveLength(3);
    expect(diff.querySelectorAll(".diff__line--removed")).toHaveLength(1);
    expect(diff.querySelector(".diff__path")?.textContent).toContain("rank.ts");

    cleanup();
    renderTranscript(CODEX_MAIN, createMockBackend(), "codex");
    await untilShown();
    const patch = within(screen.getByLabelText("Messages")).getAllByRole(
      "button",
      { name: /^apply_patch src\/search\/rank\.ts 1 line added, 1 removed$/ },
    )[0];
    await user.click(patch);
    const codexDiff = detailOf(patch)!;
    expect(codexDiff.querySelectorAll(".diff__line--added")).toHaveLength(1);
    expect(codexDiff.querySelectorAll(".diff__line--removed")).toHaveLength(1);
  });

  it("show a command with whether it passed or failed", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await untilShown();
    const command = chip("Bash rg --count marzipanpylon");
    expect(chip(/^Bash rg --count marzipanpylon .* passed$/)).toBe(command);
    expect(command.querySelector(".chip__status--passed")).toBeTruthy();
    await user.click(command);
    expect(detailOf(command)?.textContent).toContain(
      "$ rg --count marzipanpylon src/ ; bun test src/search",
    );

    cleanup();
    renderTranscript(ROBUST);
    await untilShown();
    const failed = within(screen.getByLabelText("Messages"))
      .getAllByRole("button", { name: / failed$/ })
      .find((button) => button.classList.contains("chip"));
    expect(failed?.querySelector(".chip__status--failed")).toBeTruthy();
    await user.click(failed!);
    expect(detailOf(failed!)?.textContent).toContain("Output · failed");
  });

  it("open thinking to its text", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await untilShown();
    const thinking = within(screen.getByLabelText("Messages")).getAllByRole(
      "button",
      { name: "Thinking" },
    );
    for (const button of thinking) await user.click(button);
    expect(screen.getByLabelText("Messages").textContent).toContain(
      "saffronglacier",
    );
  });

  it("all open with Expand all and close with Collapse all", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    await untilShown();
    const chips = () =>
      within(screen.getByLabelText("Messages")).getAllByRole("button", {
        expanded: undefined,
      });
    await user.click(screen.getByRole("button", { name: "Expand all" }));
    expect(
      chips().filter((button) => button.hasAttribute("aria-expanded")),
    ).not.toHaveLength(0);
    for (const button of chips()) {
      if (button.hasAttribute("aria-expanded")) {
        expect(button.getAttribute("aria-expanded")).toBe("true");
      }
    }
    await user.click(screen.getByRole("button", { name: "Collapse all" }));
    for (const button of chips()) {
      if (button.hasAttribute("aria-expanded")) {
        expect(button.getAttribute("aria-expanded")).toBe("false");
      }
    }
    expect(screen.getByRole("button", { name: "Expand all" })).toBeTruthy();
  });

  it("stay open after scrolling off screen and back", async () => {
    const user = userEvent.setup();
    const long = generateSession(5_000);
    renderTranscript(
      long.row.id,
      createMockBackend({
        library: [long.row],
        transcripts: { [sessionKey(long.row)]: long.transcript },
      }),
    );
    await untilShown();
    const first = () =>
      within(screen.getByLabelText("Messages")).getAllByRole("button", {
        name: /^Bash /,
      })[0];
    await user.click(first());
    expect(first().getAttribute("aria-expanded")).toBe("true");

    const scroller = screen.getByLabelText("Messages");
    scroller.scrollTop = 60 * 3_000;
    fireEvent.scroll(scroller);
    await waitFor(() =>
      expect(screen.queryByText("Turn 0: run the ranking tests")).toBeNull(),
    );
    scroller.scrollTop = 0;
    fireEvent.scroll(scroller);
    await screen.findByText("Turn 0: run the ranking tests");
    expect(first().getAttribute("aria-expanded")).toBe("true");
  });

  it("cut a long output with Show all, which loads the rest without freezing the interface", async () => {
    const user = userEvent.setup();
    renderTranscript(LARGE);
    await untilShown();
    const call = within(screen.getByLabelText("Messages"))
      .getAllByRole("button")
      .find((button) => button.hasAttribute("aria-expanded"))!;
    await user.click(call);
    const detail = detailOf(call)!;
    expect(detail.textContent).toMatch(
      /Showing the first 16,384 of [\d,]+ characters\./,
    );
    expect(detail.textContent).not.toContain("ultramarinefinch");

    // The main thread keeps answering while the whole output fills in.
    const gaps: number[] = [];
    let last = performance.now();
    const ticker = setInterval(() => {
      const now = performance.now();
      gaps.push(now - last);
      last = now;
    }, 5);
    await user.click(within(detail).getByRole("button", { name: "Show all" }));
    await waitFor(
      () => expect(detailOf(call)?.textContent).toContain("ultramarinefinch"),
      { timeout: 5_000 },
    );
    clearInterval(ticker);
    expect(Math.max(...gaps)).toBeLessThan(250);
    expect(detailOf(call)?.textContent).not.toContain("Show all");
  });
});

describe("a transcript's prompts", () => {
  function promptsSwitch(): HTMLInputElement {
    return screen.getByRole("switch", { name: "Only my prompts" });
  }

  /** A generated session of `count` messages, a prompt every fourth. */
  function renderGenerated(count: number) {
    const long = generateSession(count);
    renderTranscript(
      long.row.id,
      createMockBackend({
        library: [long.row],
        transcripts: { [sessionKey(long.row)]: long.transcript },
      }),
    );
  }

  /** The turns the messages on the page say they belong to, in order. */
  function turns(): number[] {
    return messages().flatMap((message) => {
      const turn = /Turn (\d+):/.exec(message.textContent ?? "");
      return turn ? [Number(turn[1])] : [];
    });
  }

  it("are shown alone on request, each named, and the conversation again after", async () => {
    renderTranscript(MAIN);
    expect(await untilShown()).toHaveLength(14);
    expect(promptsSwitch().checked).toBe(false);

    await userEvent.click(promptsSwitch());
    await waitFor(() => expect(messages()).toHaveLength(2));
    for (const message of messages()) {
      expect(message.dataset.author).toBe("person");
      expect(
        within(message).getByRole("heading", { name: "You" }),
      ).toBeTruthy();
    }
    expect(messages()[1].textContent).toContain("Keep the old ordering");
    // Nothing injected is a prompt: its switch waits.
    const context = screen.getByRole("switch", { name: "Show context" });
    expect((context as HTMLInputElement).disabled).toBe(true);

    await userEvent.click(promptsSwitch());
    await waitFor(() => expect(messages()).toHaveLength(14));
    expect((context as HTMLInputElement).disabled).toBe(false);
  });

  it("say so when the person typed nothing in the session", async () => {
    const session = generateSession(8);
    renderTranscript(
      session.row.id,
      createMockBackend({
        library: [session.row],
        transcripts: {
          [sessionKey(session.row)]: session.transcript.filter(
            (message) => message.author !== "person",
          ),
        },
      }),
    );
    await untilShown();
    await userEvent.click(promptsSwitch());
    expect(await screen.findByText("No prompts")).toBeTruthy();
    expect(messages()).toHaveLength(0);
  });

  it("open on the prompt a reply answers, and the conversation on that prompt again", async () => {
    renderGenerated(5_000);
    await untilShown();
    // Far into the conversation: its prompts are every fourth message.
    fireEvent.scroll(screen.getByLabelText("Messages"), {
      target: { scrollTop: 60 * 2_002 },
    });
    await waitFor(() => expect(Math.min(...turns())).toBeGreaterThan(100));
    const [above] = turns();

    await userEvent.click(promptsSwitch());
    await waitFor(() =>
      expect(messages().every((m) => m.dataset.author === "person")).toBe(true),
    );
    await waitFor(() => expect(turns()).toContain(above + 1), {
      timeout: 3_000,
    });
    expect(turns()).not.toContain(0);

    await userEvent.click(promptsSwitch());
    await waitFor(
      () =>
        expect(messages().some((m) => m.dataset.author === "agent")).toBe(true),
      { timeout: 3_000 },
    );
    await waitFor(() => expect(turns()).toContain(above + 1), {
      timeout: 3_000,
    });
    expect(turns()).not.toContain(0);
  });

  it("each show themselves in the conversation around them", async () => {
    renderGenerated(5_000);
    await untilShown();
    expect(
      screen.queryByRole("button", { name: "Show in conversation" }),
    ).toBeNull();
    await userEvent.click(promptsSwitch());
    const prompt = (
      await screen.findByText("Turn 12: run the ranking tests")
    ).closest("article")!;

    await userEvent.click(
      within(prompt).getByRole("button", { name: "Show in conversation" }),
    );
    expect(promptsSwitch().checked).toBe(false);
    await waitFor(
      () => {
        expect(messages().some((m) => m.dataset.author === "agent")).toBe(true);
        expect(turns()).toContain(12);
      },
      { timeout: 3_000 },
    );
    expect(turns()).not.toContain(0);
    expect(
      screen.queryByRole("button", { name: "Show in conversation" }),
    ).toBeNull();
  });

  it("stay the only messages shown in the next session opened, until switched off", async () => {
    renderTranscript(MAIN);
    await untilShown();
    await userEvent.click(promptsSwitch());
    await waitFor(() => expect(messages()).toHaveLength(2));

    // Another session opens as the switch was left.
    cleanup();
    renderTranscript(CODEX_MAIN, createMockBackend(), "codex");
    expect(promptsSwitch().checked).toBe(true);
    expect(await untilShown()).toHaveLength(2);
    expect(messages().every((m) => m.dataset.author === "person")).toBe(true);

    await userEvent.click(promptsSwitch());
    await waitFor(() =>
      expect(messages().some((m) => m.dataset.author === "agent")).toBe(true),
    );
    cleanup();
    renderTranscript(MAIN);
    expect(promptsSwitch().checked).toBe(false);
    expect(await untilShown()).toHaveLength(14);
  });

  it("stay chosen for the next session after one is shown in the conversation", async () => {
    renderTranscript(MAIN);
    await untilShown();
    await userEvent.click(promptsSwitch());
    await waitFor(() => expect(messages()).toHaveLength(2));
    await userEvent.click(
      within(messages()[1]).getByRole("button", {
        name: "Show in conversation",
      }),
    );
    expect(promptsSwitch().checked).toBe(false);

    cleanup();
    renderTranscript(CONTEXT);
    expect(promptsSwitch().checked).toBe(true);
    await untilShown();
    expect(messages().every((m) => m.dataset.author === "person")).toBe(true);
  });
});

describe("a transcript's context", () => {
  async function showContext() {
    await userEvent.click(screen.getByRole("switch", { name: "Show context" }));
  }

  it("is hidden by default and, shown, labelled by its sort", async () => {
    renderTranscript(CONTEXT);
    await untilShown();
    const toggle = screen.getByRole("switch", { name: "Show context" });
    expect((toggle as HTMLInputElement).checked).toBe(false);

    await showContext();
    await waitFor(() => expect(messages()).toHaveLength(17));
    const labels = messages()
      .filter((message) => message.dataset.author === "context")
      .map((message) => message.querySelector("h3")?.textContent);
    expect(labels).toEqual(
      expect.arrayContaining(["System reminder", "Command", "Hook output"]),
    );
    expect(screen.getByLabelText("Messages").textContent).toContain(
      "<system-reminder>",
    );

    cleanup();
    renderTranscript(CODEX_MAIN, createMockBackend(), "codex");
    await untilShown();
    await showContext();
    await waitFor(() =>
      expect(
        messages().some(
          (message) =>
            message.querySelector("h3")?.textContent === "Environment",
        ),
      ).toBe(true),
    );
    expect(
      messages().some(
        (message) =>
          message.querySelector("h3")?.textContent === "Developer message",
      ),
    ).toBe(true);
  });

  it("is never shown with the person's styling or label, in any fixture session", async () => {
    viewport = 100_000;
    const sessions = Object.keys(mockData.transcripts);
    expect(sessions).toHaveLength(21);
    for (const key of sessions) {
      const [source, id] = key.split(":");
      renderTranscript(id, createMockBackend(), source);
      await untilShown();
      await showContext();
      // Every message but turn boundaries, and of a closed rewound attempt
      // only its first.
      const transcript = mockData.transcripts[key];
      const expected = transcript.filter(
        (message, at) =>
          (message.kind.type !== "marker" ||
            !["turnStarted", "turnCompleted"].includes(message.kind.kind)) &&
          !(message.abandoned && transcript[at - 1]?.abandoned),
      );
      await waitFor(() => expect(messages()).toHaveLength(expected.length));
      for (const message of messages()) {
        if (message.dataset.author === "person") continue;
        expect(message.className, key).not.toContain("message--person");
        expect(message.getAttribute("aria-label"), key).not.toMatch(/^You\b/);
        expect(message.querySelector("h3")?.textContent ?? "", key).not.toBe(
          "You",
        );
      }
      cleanup();
    }
  });

  it("shows a compaction as a labelled marker whose summary opens in place", async () => {
    const user = userEvent.setup();
    renderTranscript(CONTEXT);
    await untilShown();
    const marker = screen.getByRole("button", {
      name: "Conversation compacted",
    });
    expect(marker.getAttribute("aria-expanded")).toBe("false");
    const transcript = screen.getByLabelText("Messages");
    expect(transcript.textContent).not.toContain(
      "This session is being continued",
    );
    await user.click(marker);
    expect(transcript.textContent).toContain("This session is being continued");
  });

  it("keeps a rewound prompt's abandoned attempt in place, closed and labelled", async () => {
    const user = userEvent.setup();
    renderTranscript(REWIND);
    await untilShown();
    const transcript = screen.getByLabelText("Messages");
    const attempt = screen.getByRole("button", { name: "Rewound attempt" });
    expect(attempt.getAttribute("aria-expanded")).toBe("false");
    expect(transcript.textContent).toContain(
      "This prompt was rewound and asked again.",
    );
    expect(transcript.textContent).not.toContain("juniperanvil");

    await user.click(attempt);
    expect(attempt.getAttribute("aria-expanded")).toBe("true");
    const text = transcript.textContent ?? "";
    const asked = text.indexOf("Should the filter use the created date");
    const abandoned = text.indexOf("juniperanvil");
    const again = text.indexOf("Filter by updated date instead");
    expect(asked).toBeGreaterThan(-1);
    expect(abandoned).toBeGreaterThan(asked);
    expect(again).toBeGreaterThan(abandoned);
    expect(
      messages().filter((message) =>
        message.classList.contains("message--abandoned"),
      ),
    ).toHaveLength(2);
  });

  it("says when records could not be read, with their counts, and shows them raw", async () => {
    const user = userEvent.setup();
    renderTranscript(ROBUST);
    const notice = await screen.findByText(
      "This session holds 1 unrecognised record and 1 malformed line. They are kept as recorded.",
    );
    expect(notice).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "View raw" }));
    const raw = await screen.findByRole("list", { name: "Raw records" });
    expect(raw.textContent).toContain("Unknown record · x-fixture-unknown");
    expect(raw.textContent).toContain("Malformed line");
    expect(raw.textContent).toContain('{"type":"x-fixture-unknown"');
    await user.click(screen.getByRole("button", { name: "Hide raw" }));
    expect(screen.queryByRole("list", { name: "Raw records" })).toBeNull();

    cleanup();
    renderTranscript(MAIN);
    await untilShown();
    expect(screen.queryByText(/could not be read/)).toBeNull();
  });
});

describe("a transcript's subagents", () => {
  /** The subagent transcript a spawning chip opened. */
  function nestedOf(button: HTMLElement): HTMLElement {
    return within(button.closest("article")!).getByRole("region", {
      name: "Subagent transcript",
    });
  }

  it("name each subagent and its message count on its spawning chip", async () => {
    renderTranscript(MAIN);
    expect(
      await screen.findByRole("button", {
        name: "Agent · general-purpose: Survey ranking call sites · 4 messages",
      }),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", {
        name: "Agent · Explore: Check the ranking docs · 3 messages",
      }),
    ).toBeTruthy();
  });

  it("open a subagent's transcript in place, with its own chips working", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    const spawn = await screen.findByRole("button", {
      name: /^Agent · general-purpose/,
    });
    await user.click(spawn);
    const nested = nestedOf(spawn);
    await waitFor(() =>
      expect(within(nested).getAllByRole("article")).toHaveLength(4),
    );
    expect(nested.textContent).toContain("tamarindbeacon");
    const inner = within(nested)
      .getAllByRole("button")
      .find((button) => button.hasAttribute("aria-expanded"))!;
    await user.click(inner);
    expect(inner.getAttribute("aria-expanded")).toBe("true");
    expect(
      inner.closest("article")!.querySelector(".tool-detail, .thinking"),
    ).toBeTruthy();
  });

  it("open a Codex subagent thread from its parent, and its own subagent two levels deep", async () => {
    const user = userEvent.setup();
    renderTranscript(CODEX_MAIN, createMockBackend(), "codex");
    const spawn = await screen.findByRole("button", {
      name: "spawn_agent · worker: Indexer · 6 messages",
    });
    await user.click(spawn);
    const child = nestedOf(spawn);
    expect(
      await within(child).findAllByText(/heliotropecanyon/),
    ).not.toHaveLength(0);
    const deeper = await within(child).findByRole("button", {
      name: "spawn_agent · explorer: Probe · 3 messages",
    });
    await user.click(deeper);
    const grandchild = nestedOf(deeper);
    await waitFor(() =>
      expect(within(grandchild).getAllByRole("article")).toHaveLength(3),
    );
  });

  it("say so when a spawning call's subagent transcript is missing", async () => {
    const user = userEvent.setup();
    const sessions = mockData.sessions.filter(
      (session) => session.id !== "ac0ffee0000000002",
    );
    renderTranscript(MAIN, createMockBackend({ sessions }));
    const missing = await screen.findByRole("button", {
      name: /^Agent · Check the ranking docs · transcript missing$/,
    });
    await user.click(missing);
    expect(missing.closest("article")!.textContent).toContain(
      "This subagent’s transcript is not in the library.",
    );
    expect(
      screen.getByRole("button", { name: /^Agent · general-purpose/ }),
    ).toBeTruthy();
  });

  it("follow Expand all and Collapse all inside a nested transcript", async () => {
    const user = userEvent.setup();
    renderTranscript(MAIN);
    const spawn = await screen.findByRole("button", {
      name: /^Agent · general-purpose/,
    });
    await user.click(screen.getByRole("button", { name: "Expand all" }));
    const nested = nestedOf(spawn);
    await waitFor(() =>
      expect(within(nested).getAllByRole("article")).toHaveLength(4),
    );
    const inner = () =>
      within(nested)
        .getAllByRole("button")
        .filter((button) => button.hasAttribute("aria-expanded"));
    for (const button of inner()) {
      expect(button.getAttribute("aria-expanded")).toBe("true");
    }
    await user.click(screen.getByRole("button", { name: "Collapse all" }));
    expect(
      screen.queryByRole("region", { name: "Subagent transcript" }),
    ).toBeNull();
  });
});
