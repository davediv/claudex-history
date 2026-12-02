import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Backend, BackendContext } from "../bridge";
import type { ExportOptions } from "../bridge/generated/ExportOptions";
import { createMockBackend } from "../bridge/mock";
import { Transcript } from "../transcript/Transcript";
import CLAUDE_CODE from "../../src-tauri/src/export/snapshots/claude-code-main.md?raw";
import CLAUDE_CODE_PLAIN from "../../src-tauri/src/export/snapshots/claude-code-main-without-tool-calls.md?raw";
import CODEX from "../../src-tauri/src/export/snapshots/codex-main.md?raw";
import CODEX_PLAIN from "../../src-tauri/src/export/snapshots/codex-main-without-tool-calls.md?raw";

const MAIN = "c1a0de00-0000-4000-8000-000000000001";
const CODEX_MAIN = "c0de0000-0000-7000-8000-000000000001";
const SUBAGENT = "ac0ffee0000000001";

beforeEach(() => {
  // The virtualizer sizes the viewport by its client box and each message
  // by its offset box, which jsdom does not lay out.
  const height = function (this: HTMLElement) {
    return this.classList.contains("transcript__scroller") ? 800 : 60;
  };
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

function renderTranscript(
  backend: Backend = createMockBackend(),
  id = MAIN,
  source = "claudeCode",
) {
  render(
    <BackendContext value={backend}>
      <Transcript source={source} id={id} />
    </BackendContext>,
  );
  return backend;
}

async function openExport(user: ReturnType<typeof userEvent.setup>) {
  await screen.findByRole("heading", { level: 2, name: "Fix search ranking" });
  await user.click(screen.getByRole("button", { name: "Export…" }));
  return screen.getByRole("dialog", { name: "Export as Markdown" });
}

describe("exporting a session", () => {
  it("opens from the transcript header with its options and its two actions, Markdown only", async () => {
    const user = userEvent.setup();
    renderTranscript();
    const dialog = await openExport(user);
    const tools = within(dialog).getByRole("switch", {
      name: "Include tool calls",
    }) as HTMLInputElement;
    const thinking = within(dialog).getByRole("switch", {
      name: "Include thinking",
    }) as HTMLInputElement;
    const mask = within(dialog).getByRole("switch", {
      name: "Mask secrets",
    }) as HTMLInputElement;
    expect([tools.checked, thinking.checked, mask.checked]).toEqual([
      true,
      false,
      true,
    ]);
    expect(dialog.textContent).toContain("Masking may miss some");
    expect(within(dialog).getByRole("button", { name: "Copy" })).toBeTruthy();
    expect(
      within(dialog).getByRole("button", { name: "Save to file…" }),
    ).toBeTruthy();
    expect(dialog.textContent).toContain("Fix search ranking");
    // Markdown is the only format: there is no choice of another.
    expect(within(dialog).queryAllByRole("radio")).toHaveLength(0);
    expect(within(dialog).queryAllByRole("combobox")).toHaveLength(0);
    expect(dialog.textContent).not.toMatch(/\b(PDF|HTML|JSON)\b/);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "Export…" }),
    );
  });

  it("copies the session's Markdown, with its tool calls or without", async () => {
    const user = userEvent.setup();
    const backend = renderTranscript();
    const sessionMarkdown = vi.spyOn(backend, "sessionMarkdown");
    const dialog = await openExport(user);

    await user.click(within(dialog).getByRole("button", { name: "Copy" }));
    expect(
      await within(dialog).findByText("Copied the session to the clipboard."),
    ).toBeTruthy();
    const withTools = await navigator.clipboard.readText();
    expect(withTools).toMatch(/^# Fix search ranking\n\n- \*\*Source:\*\* /);
    expect(withTools).toContain("\n\n## You\n\n");
    expect(withTools).toContain("**Tool call: Read**");
    expect(withTools).toContain("```diff\n");
    expect(withTools).toContain("> **Subagent transcript:**");
    expect(withTools).not.toContain("**Thinking**");

    await user.click(
      within(dialog).getByRole("switch", { name: "Include tool calls" }),
    );
    await user.click(
      within(dialog).getByRole("switch", { name: "Include thinking" }),
    );
    await user.click(within(dialog).getByRole("button", { name: "Copy" }));
    await within(dialog).findByText("Copied the session to the clipboard.");
    const plain = await navigator.clipboard.readText();
    expect(plain).toContain("## Claude");
    expect(plain).toContain("**Thinking**");
    expect(plain).not.toContain("**Tool call:");
    expect(sessionMarkdown.mock.calls.map((call) => call[2])).toEqual([
      { toolCalls: true, thinking: false, mask: true },
      { toolCalls: false, thinking: true, mask: true },
    ] satisfies ExportOptions[]);
  });

  it("saves to a file named from the title and date, and says where", async () => {
    const user = userEvent.setup();
    const backend = renderTranscript();
    const save = vi.spyOn(backend, "saveSessionMarkdown");
    const dialog = await openExport(user);
    await user.click(
      within(dialog).getByRole("button", { name: "Save to file…" }),
    );
    expect(
      await within(dialog).findByText(
        /^Saved to \/Users\/you\/Documents\/Fix search ranking 2026-11-2\d\.md$/,
      ),
    ).toBeTruthy();
    expect(save).toHaveBeenCalledWith("claudeCode", MAIN, {
      toolCalls: true,
      thinking: false,
      mask: true,
    });
  });

  it("says why a save failed, and nothing when the save panel is cancelled", async () => {
    const user = userEvent.setup();
    const failing = createMockBackend();
    failing.fail(
      "saveSessionMarkdown",
      "It could not be saved to /Volumes/Gone/session.md: No such file or directory (os error 2).",
    );
    renderTranscript(failing);
    let dialog = await openExport(user);
    await user.click(
      within(dialog).getByRole("button", { name: "Save to file…" }),
    );
    const alert = await within(dialog).findByRole("alert");
    expect(alert.textContent).toContain("The session could not be saved");
    expect(alert.textContent).toContain(
      "No such file or directory (os error 2).",
    );

    cleanup();
    renderTranscript(createMockBackend({ saveFolder: null }));
    dialog = await openExport(user);
    await user.click(
      within(dialog).getByRole("button", { name: "Save to file…" }),
    );
    await waitFor(() =>
      expect(
        within(dialog)
          .getAllByRole("button")
          .every((button) => !button.hasAttribute("aria-disabled")),
      ).toBe(true),
    );
    expect(within(dialog).queryByRole("alert")).toBeNull();
    expect(within(dialog).queryByText(/^Saved to/)).toBeNull();
  });
});

describe("masking secrets in an export", () => {
  const SECRETS = "c1a0de00-0000-4000-8000-000000000009";
  const PASSWORD = "fixture-fake-password-7731";
  const GITHUB = "ghp_FAKEfixture0123456789ABCDEF012345678";

  it("masks them unless switched off, and is on again each time the dialog opens", async () => {
    const user = userEvent.setup();
    renderTranscript(createMockBackend(), SECRETS);
    await screen.findByRole("heading", {
      level: 2,
      name: "Rotate leaked harbor credentials",
    });
    const open = async () => {
      await user.click(screen.getByRole("button", { name: "Export…" }));
      return screen.getByRole("dialog", { name: "Export as Markdown" });
    };
    const copy = async (dialog: HTMLElement) => {
      await user.click(within(dialog).getByRole("button", { name: "Copy" }));
      await within(dialog).findByText("Copied the session to the clipboard.");
      return navigator.clipboard.readText();
    };

    let dialog = await open();
    const masked = await copy(dialog);
    expect(masked).toContain("DB_PASSWORD=[masked secret]");
    expect(masked).not.toContain(PASSWORD);
    expect(masked).not.toContain(GITHUB);
    expect(masked).toContain("NODE_ENV=production");

    await user.click(
      within(dialog).getByRole("switch", { name: "Mask secrets" }),
    );
    expect(dialog.textContent).toContain("Secrets are exported as they are.");
    const original = await copy(dialog);
    expect(original).toContain(PASSWORD);
    expect(original).toContain(GITHUB);

    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    dialog = await open();
    const mask = within(dialog).getByRole("switch", {
      name: "Mask secrets",
    }) as HTMLInputElement;
    expect(mask.checked).toBe(true);
  });

  it("masks a copied message", async () => {
    const user = userEvent.setup();
    renderTranscript(createMockBackend(), SECRETS);
    const prompt = await screen.findByText(/These leaked in a CI log/);
    const message = prompt.closest(".message") ?? document.body;
    await user.click(
      within(message as HTMLElement).getByRole("button", {
        name: "Copy message as Markdown",
      }),
    );
    await waitFor(async () =>
      expect(await navigator.clipboard.readText()).toContain(
        "DB_PASSWORD=[masked secret]",
      ),
    );
    expect(await navigator.clipboard.readText()).not.toContain(PASSWORD);
    // The transcript on screen still shows what was said.
    expect(document.body.textContent).toContain(PASSWORD);
  });
});

describe("copying a message", () => {
  it("puts the message's Markdown on the clipboard", async () => {
    const user = userEvent.setup();
    const backend = renderTranscript();
    const messageMarkdown = vi.spyOn(backend, "messageMarkdown");
    await waitFor(() =>
      expect(screen.queryAllByRole("article").length).toBeGreaterThan(0),
    );
    const first = screen.getAllByRole("article")[0];
    await user.click(
      within(first).getByRole("button", { name: "Copy message as Markdown" }),
    );
    expect(await within(first).findByRole("status")).toBeTruthy();
    expect(within(first).getByRole("status").textContent).toBe("Copied");
    expect(messageMarkdown).toHaveBeenCalledWith("claudeCode", MAIN, 0);
    expect(await navigator.clipboard.readText()).toBe(
      "Search results rank stale notes above fresh ones, see the screenshot. Plan the cobalt heron migration for the ranking module, then fix the ordering.\n\n*[Image: image/png, not included]*",
    );
  });

  it("copies a subagent's message from its own transcript", async () => {
    const user = userEvent.setup();
    const backend = renderTranscript();
    const messageMarkdown = vi.spyOn(backend, "messageMarkdown");
    const spawn = await screen.findByRole("button", {
      name: /^Agent · general-purpose/,
    });
    await user.click(spawn);
    const nested = within(spawn.closest("article")!).getByRole("region", {
      name: "Subagent transcript",
    });
    await waitFor(() =>
      expect(within(nested).getAllByRole("article")).toHaveLength(4),
    );
    const last = within(nested).getAllByRole("article").at(-1)!;
    await user.click(
      within(last).getByRole("button", { name: "Copy message as Markdown" }),
    );
    await within(last).findByRole("status");
    expect(messageMarkdown.mock.calls[0].slice(0, 2)).toEqual([
      "claudeCode",
      SUBAGENT,
    ]);
    expect(await navigator.clipboard.readText()).toContain("tamarindbeacon");
  });

  it("says when a message could not be copied", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    backend.fail("messageMarkdown", "This message is not in the library.");
    renderTranscript(backend);
    await waitFor(() =>
      expect(screen.queryAllByRole("article").length).toBeGreaterThan(0),
    );
    const first = screen.getAllByRole("article")[0];
    await user.click(
      within(first).getByRole("button", { name: "Copy message as Markdown" }),
    );
    const status = await within(first).findByRole("status");
    expect(status.textContent).toBe("Not copied");
    expect(status.getAttribute("title")).toBe(
      "This message is not in the library.",
    );
  });
});

describe("the mock's Markdown", () => {
  /** `markdown` without the lines whose times depend on the zone. */
  const zoneless = (markdown: string) =>
    markdown.replace(/^- \*\*(Started|Last active):\*\* .*$/gm, "- (time)");

  it("matches the core's snapshot for each source, with and without tool calls", async () => {
    const backend = createMockBackend();
    const cases: [string, string, string, boolean][] = [
      ["claudeCode", MAIN, CLAUDE_CODE, true],
      ["claudeCode", MAIN, CLAUDE_CODE_PLAIN, false],
      ["codex", CODEX_MAIN, CODEX, true],
      ["codex", CODEX_MAIN, CODEX_PLAIN, false],
    ];
    for (const [source, id, snapshot, toolCalls] of cases) {
      const markdown = await backend.sessionMarkdown(source, id, {
        toolCalls,
        thinking: true,
        mask: true,
      });
      expect(zoneless(markdown)).toBe(zoneless(snapshot));
    }
  });
});
