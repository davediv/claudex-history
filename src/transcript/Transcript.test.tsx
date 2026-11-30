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

import { type Backend, BackendContext, BridgeError } from "../bridge";
import { createMockBackend } from "../bridge/mock";
import { generateSession } from "../bridge/mock-generate";
import { Transcript } from "./Transcript";

/** Rendered heights jsdom lacks: a viewport this tall, messages this tall. */
const VIEWPORT = 800;
const MESSAGE = 60;

/** The height jsdom does not lay out: the viewport's, or a message's. */
function height(this: HTMLElement): number {
  return this.classList.contains("transcript__scroller") ? VIEWPORT : MESSAGE;
}

beforeEach(() => {
  // The virtualizer sizes the viewport by its client box and each message
  // by its offset box.
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
    height,
  );
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(
    height,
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
const MULTIFOLDER = "c1a0de00-0000-4000-8000-000000000004";
const ROBUST = "c1a0de00-0000-4000-8000-000000000007";
const LARGE = "c1a0de00-0000-4000-8000-000000000008";
const CODEX_MAIN = "c0de0000-0000-7000-8000-000000000001";

function renderTranscript(
  id: string,
  backend: Backend = createMockBackend(),
  source = "claudeCode",
  openedAt?: number,
) {
  render(
    <BackendContext value={backend}>
      <Transcript source={source} id={id} openedAt={openedAt} />
    </BackendContext>,
  );
  return backend;
}

function messages(): HTMLElement[] {
  return screen.queryAllByRole("article");
}

async function untilShown(): Promise<HTMLElement[]> {
  await waitFor(() => expect(messages().length).toBeGreaterThan(0));
  return messages();
}

describe("a transcript", () => {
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

  it("never shows a context message", async () => {
    renderTranscript(CONTEXT);
    const shown = await untilShown();
    // cc-context: 3 from the person and 6 from the agent; 8 context.
    expect(shown).toHaveLength(9);
    for (const message of shown) {
      expect(message.getAttribute("aria-label")).not.toMatch(/^Context/);
    }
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
      transcripts: { [`claudeCode:${long.row.id}`]: long.transcript },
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
    expect(command.getAttribute("aria-label")).toMatch(/ passed$/);
    expect(command.querySelector(".chip__status--passed")).toBeTruthy();
    await user.click(command);
    expect(detailOf(command)?.textContent).toContain(
      "$ rg --count marzipanpylon src/ ; bun test src/search",
    );

    cleanup();
    renderTranscript(ROBUST);
    await untilShown();
    const failed = within(screen.getByLabelText("Messages"))
      .getAllByRole("button")
      .find((button) => button.getAttribute("aria-label")?.endsWith("failed"));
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
        transcripts: { [`claudeCode:${long.row.id}`]: long.transcript },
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
