// Resume and Copy command (FEAT-P4-002, US-27, US-29, D-82).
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
import type { SessionRow } from "../bridge/generated/SessionRow";
import { createMockBackend, mockData } from "../bridge/mock";
import { QuickSearch } from "../panel/QuickSearch";
import {
  option,
  renderShell,
  stubTranscriptLayout,
  untilListed,
} from "../test/shell";

const TITLE = "Fix search ranking";
const MAIN = "c1a0de00-0000-4000-8000-000000000001";

/** The fixture library with `cc-main`'s source file gone. */
function withMainDeleted(): SessionRow[] {
  return mockData.library.map((row) =>
    row.id === MAIN ? { ...row, state: "sourceDeleted" } : row,
  );
}

async function openTranscript(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await untilListed(TITLE));
  await screen.findByRole("heading", { level: 2, name: TITLE });
  return screen.getByRole("group", { name: "Resume" });
}

beforeEach(() => {
  localStorage.clear();
  stubTranscriptLayout();
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("resuming from the transcript header", () => {
  it("resumes the open session in the terminal and copies its command", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const resumeSession = vi.spyOn(backend, "resumeSession");
    renderShell(backend);
    const group = await openTranscript(user);

    await user.click(within(group).getByRole("button", { name: "Resume" }));
    expect(resumeSession).toHaveBeenCalledWith("claudeCode", MAIN);
    expect(await screen.findByText("Resumed in your terminal.")).toBeTruthy();

    await user.click(
      within(group).getByRole("button", { name: "More ways to resume" }),
    );
    await user.click(screen.getByRole("menuitem", { name: "Copy command" }));
    await screen.findByText("Copied the resume command.");
    expect(await navigator.clipboard.readText()).toBe(
      `cd /tmp/claudex-fixtures/quartz-app && claude --resume ${MAIN}`,
    );
  });

  it("is off, with the reason shown, when only the archive copy is left", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({ library: withMainDeleted() });
    const resumeSession = vi.spyOn(backend, "resumeSession");
    renderShell(backend);
    const group = await openTranscript(user);
    const resume = within(group).getByRole("button", { name: "Resume" });
    expect(resume.getAttribute("aria-disabled")).toBe("true");
    const reason =
      "Its source file is gone, so Claude Code cannot resume it: only the archive copy is left.";
    expect(resume.getAttribute("title")).toBe(reason);
    expect(screen.getByText(`Resume is off. ${reason}`)).toBeTruthy();

    await user.click(resume);
    expect(resumeSession).not.toHaveBeenCalled();
    expect((await screen.findByRole("alert")).textContent).toBe(reason);
  });

  it("says what macOS refused, and how to allow it", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const refusal =
      "macOS did not let Claudex History control Terminal. Allow it in System Settings › Privacy & Security › Automation: turn on Terminal under Claudex History, then press Resume again.";
    backend.fail("resumeSession", refusal);
    renderShell(backend);
    const group = await openTranscript(user);
    await user.click(within(group).getByRole("button", { name: "Resume" }));
    expect((await screen.findByRole("alert")).textContent).toBe(refusal);
  });
});

describe("opening in the desktop app", () => {
  it("asks the vendor's desktop app from the menu beside Resume", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const openInDesktop = vi.spyOn(backend, "openInDesktop");
    renderShell(backend);
    const group = await openTranscript(user);
    await user.click(
      within(group).getByRole("button", { name: "More ways to resume" }),
    );
    await user.click(
      screen.getByRole("menuitem", { name: "Open in desktop app" }),
    );
    expect(openInDesktop).toHaveBeenCalledWith("claudeCode", MAIN);
    expect(
      await screen.findByText("Asked the Claude desktop app to open it."),
    ).toBeTruthy();
  });

  it("opens and closes the menu from the button beside Resume, which keeps focus", async () => {
    const user = userEvent.setup();
    renderShell();
    const group = await openTranscript(user);
    const more = within(group).getByRole("button", {
      name: "More ways to resume",
    });
    await user.click(more);
    expect(more.getAttribute("aria-expanded")).toBe("true");
    await user.click(more);
    expect(screen.queryByRole("menu")).toBeNull();
    expect(more.getAttribute("aria-expanded")).toBe("false");

    await user.click(more);
    expect(document.activeElement).toBe(
      screen.getByRole("menuitem", { name: "Open in desktop app" }),
    );
    // The arrows move between its items.
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(
      screen.getByRole("menuitem", { name: "Copy command" }),
    );
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(more);
  });

  it("names what is missing when the route is unavailable", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const missing =
      "The Claude Code CLI (claude) was not found, and it is what asks the Claude desktop app to open a session. Install Claude Code, or add it to your PATH.";
    backend.fail("openInDesktop", missing);
    renderShell(backend);
    const group = await openTranscript(user);
    await user.click(
      within(group).getByRole("button", { name: "More ways to resume" }),
    );
    await user.click(
      screen.getByRole("menuitem", { name: "Open in desktop app" }),
    );
    expect((await screen.findByRole("alert")).textContent).toBe(missing);
  });

  it("is off, with the reason, when only the archive copy is left", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({ library: withMainDeleted() });
    const openInDesktop = vi.spyOn(backend, "openInDesktop");
    renderShell(backend);
    const group = await openTranscript(user);
    await user.click(
      within(group).getByRole("button", { name: "More ways to resume" }),
    );
    const item = screen.getByRole("menuitem", { name: "Open in desktop app" });
    expect(item.getAttribute("aria-disabled")).toBe("true");
    expect(item.getAttribute("title")).toContain("Its source file is gone");
    await user.click(item);
    expect(openInDesktop).not.toHaveBeenCalled();
  });

  it("is in a list row's menu too", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const openInDesktop = vi.spyOn(backend, "openInDesktop");
    renderShell(backend);
    fireEvent.contextMenu(await untilListed("Tune search ranking"), {
      clientX: 40,
      clientY: 80,
    });
    await user.click(
      screen.getByRole("menuitem", { name: "Open in desktop app" }),
    );
    expect(openInDesktop).toHaveBeenCalledWith(
      "codex",
      "c0de0000-0000-7000-8000-000000000001",
    );
    expect(
      await screen.findByText("Asked the Codex desktop app to open it."),
    ).toBeTruthy();
  });
});

describe("resuming from the list", () => {
  it("offers Resume and Copy resume command in a row's menu", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const resumeSession = vi.spyOn(backend, "resumeSession");
    renderShell(backend);
    fireEvent.contextMenu(await untilListed(TITLE), {
      clientX: 40,
      clientY: 80,
    });
    await user.click(screen.getByRole("menuitem", { name: "Resume" }));
    expect(resumeSession).toHaveBeenCalledWith("claudeCode", MAIN);

    fireEvent.contextMenu(option(TITLE) as HTMLElement, {
      clientX: 40,
      clientY: 80,
    });
    await user.click(
      screen.getByRole("menuitem", { name: "Copy resume command" }),
    );
    await waitFor(async () =>
      expect(await navigator.clipboard.readText()).toContain(
        `claude --resume ${MAIN}`,
      ),
    );
  });

  it("resumes the selected row with Cmd+Enter", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const resumeSession = vi.spyOn(backend, "resumeSession");
    renderShell(backend);
    await user.click(await untilListed(TITLE));
    screen.getByRole("listbox", { name: "Sessions" }).focus();
    await user.keyboard("{Meta>}{Enter}{/Meta}");
    await waitFor(() =>
      expect(resumeSession).toHaveBeenCalledWith("claudeCode", MAIN),
    );
  });

  it("disables both menu items, with the reason, when the source file is gone", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({ library: withMainDeleted() });
    const resumeSession = vi.spyOn(backend, "resumeSession");
    renderShell(backend);
    fireEvent.contextMenu(await untilListed(TITLE), {
      clientX: 40,
      clientY: 80,
    });
    const item = screen.getByRole("menuitem", { name: "Resume" });
    expect(item.getAttribute("aria-disabled")).toBe("true");
    expect(item.getAttribute("title")).toContain("Its source file is gone");
    expect(
      screen
        .getByRole("menuitem", { name: "Copy resume command" })
        .getAttribute("aria-disabled"),
    ).toBe("true");
    await user.click(item);
    expect(resumeSession).not.toHaveBeenCalled();
  });
});

describe("resuming from the quick-search panel", () => {
  it("resumes the selected hit's session with Cmd+Enter and puts the panel away", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const resumeSession = vi.spyOn(backend, "resumeSession");
    const hidePanel = vi.spyOn(backend, "hidePanel");
    render(
      <BackendContext value={backend}>
        <QuickSearch />
      </BackendContext>,
    );
    await user.type(
      screen.getByRole("searchbox", { name: "Search" }),
      "cobalt heron migration",
    );
    await screen.findByRole("listbox", { name: "Quick search results" });
    const first = screen.getAllByRole("option")[0];
    await user.keyboard("{Meta>}{Enter}{/Meta}");
    await waitFor(() => expect(resumeSession).toHaveBeenCalledTimes(1));
    const [source, id] = resumeSession.mock.calls[0];
    const listed = mockData.library.find(
      (row) => row.source === source && row.id === id,
    );
    expect(first.textContent).toContain(listed?.title);
    await waitFor(() => expect(hidePanel).toHaveBeenCalledTimes(1));
  });
});

describe("choosing the terminal", () => {
  it("lists only the installed terminals, Terminal first, and saves the choice", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({ terminals: ["terminal", "ghostty"] });
    renderShell(backend);
    await user.keyboard("{Meta>},{/Meta}");
    const choice = await screen.findByRole("radiogroup", { name: "Terminal" });
    const names = within(choice)
      .getAllByRole("radio")
      .map((radio) => radio.closest("label")?.textContent ?? radio.textContent);
    expect(names).toEqual(["Terminal", "Ghostty"]);
    await user.click(within(choice).getByRole("radio", { name: "Ghostty" }));
    await waitFor(async () =>
      expect((await backend.settings()).terminal).toBe("ghostty"),
    );
  });

  it("keeps a chosen terminal that is gone, by its name, marked not installed", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({
      terminals: ["terminal"],
      settings: { terminal: "warp" },
    });
    renderShell(backend);
    await user.keyboard("{Meta>},{/Meta}");
    const choice = await screen.findByRole("radiogroup", { name: "Terminal" });
    await waitFor(() =>
      expect(
        within(choice)
          .getAllByRole("radio")
          .map((radio) => radio.textContent),
      ).toEqual(["Terminal", "Warp (not installed)"]),
    );
    expect(
      within(choice)
        .getByRole("radio", { name: "Warp (not installed)" })
        .getAttribute("aria-checked"),
    ).toBe("true");
  });
});
