// The quick-search panel (FEAT-P3-006, US-18, US-19).
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { IndexStatus } from "../bridge/generated/IndexStatus";
import type { PanelHit } from "../bridge/generated/PanelHit";
import { createMockBackend, mockData } from "../bridge/mock";
import { NO_CHIPS } from "../bridge/mock-search";
import { SettingsDialog } from "../settings/Settings";
import { SettingsProvider } from "../settings/SettingsProvider";
import { hotkeyKeys, keysLabel, NO_HOTKEY } from "../shortcuts/registry";
import {
  badgeSource,
  currentHotkey,
  renderOn,
  renderPanel,
  renderShell,
  searchField,
  untilListed,
} from "../test/shell";
import { hotkeyFromEvent } from "./hotkey";

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function results() {
  return screen.findByRole("listbox", { name: "Quick search results" });
}

describe("the quick-search panel", () => {
  it("starts empty, and shows ranked hits with highlighted snippets as it is typed", async () => {
    const user = userEvent.setup();
    renderPanel();
    expect(screen.getByText("Search every session")).toBeTruthy();
    await user.type(searchField(), "cobalt heron");
    const list = await results();
    const rows = within(list).getAllByRole("option");
    expect(rows.length).toBeGreaterThan(0);
    expect(rows[0].getAttribute("aria-selected")).toBe("true");
    expect(
      within(rows[0])
        .getAllByText(/cobalt|heron/i, { selector: "mark" })
        .map((mark) => mark.textContent?.toLowerCase()),
    ).toContain("cobalt");
  });

  it("reads operators as the main window does", async () => {
    const user = userEvent.setup();
    renderPanel();
    await user.type(searchField(), "source:codex ");
    expect(
      [...document.querySelectorAll(".search-chip .chip__label")].map(
        (chip) => chip.textContent,
      ),
    ).toEqual(["source:codex"]);
    // A chip narrows a search but is not one: the help stays.
    expect(screen.getByText("Search every session")).toBeTruthy();
    await user.type(searchField(), "cobalt");
    const rows = within(await results()).getAllByRole("option");
    for (const row of rows) {
      expect(badgeSource(row)).toBe("Codex");
    }
  });

  it("says when nothing matches, and when the index is still being built", async () => {
    const user = userEvent.setup();
    const running: IndexStatus = {
      ...mockData.indexStatus,
      running: true,
      progress: { job: "index", done: 3, total: 21 },
      lastRun: null,
    };
    renderPanel(createMockBackend({ indexStatus: running }));
    expect(await screen.findByText(/index is still being built/)).toBeTruthy();
    await user.type(searchField(), "zzzqqqnothing");
    expect(
      await screen.findByText("No matches for “zzzqqqnothing”"),
    ).toBeTruthy();
  });

  it("asks for a second letter rather than search for one", async () => {
    const user = userEvent.setup();
    renderPanel();
    await user.type(searchField(), "c");
    const hint = { selector: ".empty-state__title" };
    expect(await screen.findByText("Keep typing", hint)).toBeTruthy();
    expect(screen.queryByText(/No matches for/)).toBeNull();
    await user.type(searchField(), "obalt");
    expect(
      within(await results()).getAllByRole("option").length,
    ).toBeGreaterThan(0);
  });

  it("moves with the arrows and opens the selected hit in the main window", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const openHit = vi.spyOn(backend, "openHit");
    renderPanel(backend);
    await user.type(searchField(), "ranking");
    const rows = within(await results()).getAllByRole("option");
    expect(rows.length).toBeGreaterThan(1);
    await user.keyboard("{ArrowDown}");
    expect(rows[1].getAttribute("aria-selected")).toBe("true");
    expect(searchField().getAttribute("aria-activedescendant")).toBe(
      rows[1].id,
    );
    await user.keyboard("{Enter}");
    expect(openHit).toHaveBeenCalledTimes(1);
    const chosen = openHit.mock.calls[0][0];
    expect(rows[1].textContent).toContain(
      chosen.group.session.title ?? "Untitled session",
    );
  });

  it("copies the selected hit's message with Cmd+C, and closes with Esc", async () => {
    const user = userEvent.setup();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    const backend = createMockBackend();
    const hidePanel = vi.spyOn(backend, "hidePanel");
    renderPanel(backend);
    await user.type(searchField(), "cobalt heron migration");
    await results();
    await user.keyboard("{Meta>}c{/Meta}");
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    expect(writeText.mock.calls[0][0]).toMatch(/cobalt heron/i);
    expect(
      screen.getAllByRole("status").map((status) => status.textContent),
    ).toContain("Copied the message.");
    await user.keyboard("{Escape}");
    expect(hidePanel).toHaveBeenCalledTimes(1);
  });

  it("says why a message could not be copied, as the core words it", async () => {
    const user = userEvent.setup();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    const backend = createMockBackend();
    backend.fail("panelCopy", "This message is not in the library.");
    renderPanel(backend);
    await user.type(searchField(), "cobalt heron migration");
    await results();
    await user.keyboard("{Meta>}c{/Meta}");
    expect((await screen.findByRole("alert")).textContent).toBe(
      "This message is not in the library.",
    );
    expect(writeText).not.toHaveBeenCalled();
  });

  it("masks the secrets in the message Cmd+C copies", async () => {
    const user = userEvent.setup();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    const backend = createMockBackend();
    const panelCopy = vi.spyOn(backend, "panelCopy");
    renderPanel(backend);
    await user.type(searchField(), "leaked in a CI log");
    await results();
    await user.keyboard("{Meta>}c{/Meta}");
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    const copied = String(writeText.mock.calls[0][0]);
    // The core writes and masks it, from the hit's message and part.
    expect(panelCopy).toHaveBeenCalledTimes(1);
    const [, , , part] = panelCopy.mock.calls[0];
    expect(part).toBe("text");
    expect(copied).toContain("These leaked in a CI log.");
    expect(copied).toContain("DB_PASSWORD=[masked secret]");
    expect(copied).not.toContain("fixture-fake-password-7731");
    expect(copied).toContain("NODE_ENV=production");
  });

  it("takes the keys and tells the core it is on screen when shown", async () => {
    const backend = createMockBackend();
    const panelShown = vi.spyOn(backend, "panelShown");
    renderPanel(backend);
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    expect(document.activeElement).toBe(searchField());
    await waitFor(() => expect(panelShown).toHaveBeenCalledTimes(1));
  });
});

describe("a hit chosen in the panel", () => {
  it("opens the main window on its session", async () => {
    const backend = renderShell();
    await untilListed("Fix search ranking");
    const results = await backend.search({
      text: "cobalt heron",
      filter: "mine",
      order: "relevance",
      chips: { ...NO_CHIPS, sources: ["codex"] },
      includeTools: false,
    });
    if (!results) throw new Error("the mock searches");
    const group = results.groups[0];
    const hit: PanelHit = { group, hit: group.hits[0] };
    act(() => backend.emit("openHit", hit));
    const transcript = await screen.findByRole("region", {
      name: "Transcript",
    });
    expect(
      await within(transcript).findByRole("heading", {
        name: group.session.title ?? "Untitled session",
      }),
    ).toBeTruthy();
  });
});

describe("the hotkey", () => {
  it("is recorded from a key press and shown as macOS writes it", () => {
    const press = (code: string, held: Partial<KeyboardEvent> = {}) =>
      hotkeyFromEvent({
        code,
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: false,
        ...held,
      });
    expect(press("Space", { altKey: true, shiftKey: true })).toBe(
      "Alt+Shift+Space",
    );
    expect(press("KeyK", { metaKey: true, ctrlKey: true })).toBe(
      "Control+Super+KeyK",
    );
    expect(press("ShiftLeft", { shiftKey: true })).toBeNull();
    const shown = (hotkey: string) => keysLabel(hotkeyKeys(hotkey)).shown;
    expect(shown("Alt+Shift+Space")).toBe("⌥⇧Space");
    expect(shown("Shift+Alt+Space")).toBe("⌥⇧Space");
    expect(shown("Control+Super+KeyK")).toBe("⌃⌘K");
    expect(shown("CommandOrControl+Digit1")).toBe("⌘1");
  });

  it("can be changed, refused with the previous one kept, and cleared in settings", async () => {
    const user = userEvent.setup();
    renderOn(
      <SettingsProvider>
        <SettingsDialog
          onClose={() => undefined}
          onShowShortcuts={() => undefined}
        />
      </SettingsProvider>,
    );
    await waitFor(() => expect(currentHotkey()).toBe("⌥⇧Space"));

    await user.click(screen.getByRole("button", { name: "Change…" }));
    const recorder = screen.getByRole("button", { name: "Press a shortcut…" });
    fireEvent.keyDown(recorder, {
      key: "k",
      code: "KeyK",
      ctrlKey: true,
      altKey: true,
    });
    await waitFor(() => expect(currentHotkey()).toBe("⌃⌥K"));

    await user.click(screen.getByRole("button", { name: "Change…" }));
    fireEvent.keyDown(
      screen.getByRole("button", { name: "Press a shortcut…" }),
      { key: "K", code: "KeyK", shiftKey: true },
    );
    expect(
      (await screen.findByText(/needs Command, Control or Option/)).textContent,
    ).toBeTruthy();
    expect(currentHotkey()).toBe("⌃⌥K");

    await user.click(screen.getByRole("button", { name: "Clear" }));
    await waitFor(() => expect(currentHotkey()).toBe(NO_HOTKEY));
  });
});
