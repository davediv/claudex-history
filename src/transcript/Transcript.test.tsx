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

  it("shows tool calls and thinking as one-line chips that do not expand yet", async () => {
    renderTranscript(MAIN);
    await untilShown();
    const transcript = screen.getByLabelText("Messages");
    const chips = [...transcript.querySelectorAll(".chip")];
    expect(chips.some((chip) => chip.textContent === "Thinking")).toBe(true);
    const tools = chips.filter((chip) => chip.querySelector(".chip__tool"));
    expect(tools.length).toBeGreaterThan(3);
    for (const chip of tools) {
      expect(chip.querySelector(".chip__tool")?.textContent).toBeTruthy();
      expect(chip.tagName).toBe("SPAN");
    }
    expect(
      tools.some((chip) => chip.querySelector(".chip__target")?.textContent),
    ).toBe(true);
    expect(within(transcript).queryAllByRole("button")).toHaveLength(0);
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
