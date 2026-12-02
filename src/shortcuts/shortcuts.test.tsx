// Keyboard reach (UI-P5-001, NFR-12, D-88): the shortcut registry, the sheet
// built from it, the inventory of §3's actions, and runs through the app
// and the session list by keyboard alone.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import { DEFAULT_SETTINGS } from "../bridge/mock";
import {
  named,
  renderShell,
  searchFor,
  stubTranscriptLayout,
  tabTo,
  untilListed,
} from "../test/shell";
import { KEYBOARD_ACTIONS, NO_ACTION } from "./inventory";
import { MACOS_SHORTCUTS } from "./macos";
import {
  ariaKeys,
  combination,
  hotkeyKeys,
  isShortcut,
  keysLabel,
  PLACES,
  SHORTCUTS,
  type ShortcutId,
  shortcutKey,
} from "./registry";

beforeEach(() => {
  localStorage.clear();
  stubTranscriptLayout();
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

type User = ReturnType<typeof userEvent.setup>;

/**
 * Counts the presses of a pointer, heard before anything else hears them,
 * until the test ends, pass or fail; returns how many there have been.
 */
function watchPointer(): () => number {
  let pressed = 0;
  const press = () => (pressed += 1);
  const kinds = ["pointerdown", "mousedown", "contextmenu"];
  for (const kind of kinds) document.addEventListener(kind, press, true);
  onTestFinished(() => {
    for (const kind of kinds) document.removeEventListener(kind, press, true);
  });
  return () => pressed;
}

const ids = Object.keys(SHORTCUTS) as ShortcutId[];

/** `keys` in one spelling, whatever order its modifiers are written in. */
function canonical(keys: string): string {
  const { key, meta, control, alt, shift } = combination(keys);
  return [
    control && "Control",
    alt && "Alt",
    shift && "Shift",
    meta && "Meta",
    key.length === 1 ? key.toUpperCase() : key,
  ]
    .filter(Boolean)
    .join("+");
}

/** Whether `keys` holds a modifier other than Shift: a command, not a key. */
const isCommand = (keys: string) => {
  const { meta, control, alt } = combination(keys);
  return meta || control || alt;
};

const MACOS = new Map(
  Object.entries(MACOS_SHORTCUTS).map(([keys, meaning]) => [
    canonical(keys),
    meaning,
  ]),
);

/** Opens the selected session's menu, and goes to its item `name`. */
async function menuItem(user: User, name: string) {
  await user.keyboard("{Shift>}{F10}{/Shift}");
  const menu = await screen.findByRole("menu");
  expect(menu.contains(document.activeElement)).toBe(true);
  for (let step = 0; step < 10; step += 1) {
    if (document.activeElement?.textContent === name) return;
    await user.keyboard("{ArrowDown}");
  }
  throw new Error(`The menu has no ${name}`);
}

describe("the shortcut registry", () => {
  it("gives every shortcut an action, a place and its keys", () => {
    for (const id of ids) {
      const shortcut = SHORTCUTS[id];
      expect(shortcut.action, id).not.toBe("");
      expect(PLACES, id).toContain(shortcut.place);
      expect(shortcut.keys.length, id).toBeGreaterThan(0);
    }
  });

  it("binds no keys twice in one place, nor a window's command twice", () => {
    // Each control of this place has its own keys: a choice, a divider, the
    // chart. Elsewhere, one place's keys do one thing.
    const ownControls = "Choices, dividers and charts";
    for (const place of PLACES.filter((place) => place !== ownControls)) {
      const keys = ids
        .filter((id) => SHORTCUTS[id].place === place)
        .flatMap((id) => SHORTCUTS[id].keys.map(canonical));
      expect(new Set(keys).size, place).toBe(keys.length);
    }
    // A command (Command, Control or Option held) does one thing in a
    // window, whatever has the focus; the panel is a window of its own.
    for (const panel of [false, true]) {
      const commands = ids
        .filter(
          (id) => (SHORTCUTS[id].place === "Quick-search panel") === panel,
        )
        .flatMap((id) => SHORTCUTS[id].keys.filter(isCommand).map(canonical));
      expect(new Set(commands).size).toBe(commands.length);
    }
  });

  it("collides with no standard macOS shortcut, and uses one only for its own meaning", () => {
    for (const id of ids) {
      const { keys, standard } = SHORTCUTS[id];
      for (const key of keys) {
        expect(
          [key, MACOS.get(canonical(key)) ?? null],
          `${id}: ${key}`,
        ).toEqual([key, standard ?? null]);
      }
    }
    // The quick-search hotkey the app proposes is free too.
    const hotkey = hotkeyKeys(DEFAULT_SETTINGS.quickSearchHotkey ?? "");
    expect(hotkey).toBe("Alt+Shift+Space");
    expect(MACOS.get(canonical(hotkey))).toBeUndefined();
  });

  it("matches a key press only with exactly its modifiers", () => {
    const press = (key: string, held: Partial<KeyboardEvent> = {}) => ({
      key,
      metaKey: false,
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      ...held,
    });
    expect(isShortcut("focusSearch", press("k", { metaKey: true }))).toBe(true);
    expect(isShortcut("focusSearch", press("K", { metaKey: true }))).toBe(true);
    expect(
      isShortcut("focusSearch", press("k", { metaKey: true, shiftKey: true })),
    ).toBe(false);
    expect(isShortcut("focusSearch", press("k"))).toBe(false);
    expect(
      isShortcut("toggleSidebar", press("s", { metaKey: true, ctrlKey: true })),
    ).toBe(true);
    expect(isShortcut("shortcuts", press("/", { metaKey: true }))).toBe(true);
    expect(isShortcut("press", press(" "))).toBe(true);
    expect(isShortcut("menu", press("F10", { shiftKey: true }))).toBe(true);
    expect(isShortcut("menu", press("ContextMenu"))).toBe(true);
    expect(isShortcut("findNext", press("Enter", { shiftKey: true }))).toBe(
      false,
    );
    expect(isShortcut("findPrevious", press("Enter", { shiftKey: true }))).toBe(
      true,
    );
  });

  it("matches nothing while an input method is composing", () => {
    const enter = {
      key: "Enter",
      metaKey: false,
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
    };
    expect(shortcutKey("findNext", enter)).toBe("Enter");
    expect(isShortcut("findNext", { ...enter, isComposing: true })).toBe(false);
    expect(
      shortcutKey("findNext", { ...enter, nativeEvent: { isComposing: true } }),
    ).toBeNull();
  });

  it("names several shortcuts' keys for aria-keyshortcuts at once", () => {
    expect(ariaKeys("menu", "resume")).toBe("Shift+F10 ContextMenu Meta+Enter");
  });

  it("names keys as macOS writes them and as they are read out", () => {
    expect(keysLabel("Control+Meta+S")).toEqual({
      shown: "⌃⌘S",
      spoken: "Control Command S",
    });
    expect(keysLabel("Meta+,")).toEqual({
      shown: "⌘,",
      spoken: "Command Comma",
    });
    expect(keysLabel("Shift+Enter")).toEqual({
      shown: "⇧↩",
      spoken: "Shift Return",
    });
    expect(ariaKeys("menu")).toBe("Shift+F10 ContextMenu");
    expect(hotkeyKeys("Control+Alt+KeyK")).toBe("Control+Alt+K");
    expect(hotkeyKeys("Super+Shift+Digit1")).toBe("Meta+Shift+1");
  });
});

describe("the shortcut sheet", () => {
  it("opens with Command-/ and lists every shortcut, focus going back as it closes", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.keyboard("{Meta>}k{/Meta}");
    const search = document.activeElement;
    await user.keyboard("{Meta>}/{/Meta}");
    const sheet = within(
      await screen.findByRole("dialog", { name: "Keyboard shortcuts" }),
    );

    for (const place of PLACES) {
      sheet.getByRole("heading", { name: place });
    }
    for (const id of ids) {
      const { action, keys } = SHORTCUTS[id];
      const line = sheet.getByText(action).closest(".shortcuts__line");
      expect(line, id).toBeTruthy();
      const spoken = [...line!.querySelectorAll("kbd")].map(
        (element) => element.querySelector(".visually-hidden")?.textContent,
      );
      expect(spoken, id).toEqual(keys.map((key) => keysLabel(key).spoken));
    }
    // The quick-search hotkey, as the settings hold it.
    expect(sheet.getByText("Option Shift Space")).toBeTruthy();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(search);
  });

  it("opens from Settings too, focus going back to where it was before them", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.keyboard("{Meta>}k{/Meta}");
    const search = document.activeElement;
    await user.keyboard("{Meta>},{/Meta}");
    await screen.findByRole("dialog", { name: "Settings" });
    await tabTo(user, named("Show shortcuts"));
    await user.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(search);
  });

  it("names, on every control that has one, a shortcut the registry binds", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.click(await untilListed("Fix search ranking"));
    await screen.findByRole("heading", {
      level: 2,
      name: "Fix search ranking",
    });
    await user.keyboard("{Meta>},{/Meta}");
    await screen.findByRole("dialog", { name: "Settings" });

    const bound = new Set(ids.flatMap((id) => SHORTCUTS[id].keys));
    const naming = [...document.querySelectorAll("[aria-keyshortcuts]")];
    expect(naming.length).toBeGreaterThan(5);
    for (const element of naming) {
      for (const keys of element
        .getAttribute("aria-keyshortcuts")!
        .split(" ")) {
        expect(bound, keys).toContain(keys);
      }
    }
  });
});

describe("the keyboard inventory", () => {
  it("holds every story of §3, each action by shortcuts the registry binds", () => {
    const stories = new Set([
      ...KEYBOARD_ACTIONS.map((entry) => entry.story),
      ...Object.keys(NO_ACTION),
    ]);
    for (let number = 1; number <= 44; number += 1) {
      const story = `US-${String(number).padStart(2, "0")}`;
      expect(stories, story).toContain(story);
    }
    for (const entry of KEYBOARD_ACTIONS) {
      expect(entry.how, entry.action).not.toBe("");
      for (const id of entry.shortcuts) {
        expect(SHORTCUTS[id], `${entry.action}: ${id}`).toBeTruthy();
      }
      // A story the app does on its own has no actions besides.
      expect(NO_ACTION[entry.story], entry.story).toBeUndefined();
    }
  });
});

describe("by keyboard alone", () => {
  it("searches, opens a hit, expands a tool call, finds, exports, tags, and opens settings and the sheet", async () => {
    // No pointer is used: a pointer's press would be heard here first.
    const pointed = watchPointer();
    const user = userEvent.setup();
    renderShell();
    const transcript = () =>
      within(screen.getByRole("region", { name: "Transcript" }));

    // Search, and open the first hit on its message.
    await searchFor(user, "cobalt heron migration");
    await screen.findByRole("listbox", { name: "Search results" });
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(
        screen
          .getByRole("region", { name: "Transcript" })
          .querySelector("[data-find-active]"),
      ).toBeTruthy(),
    );

    // Expand a tool call from its chip.
    const chip = await tabTo(
      user,
      (focused) =>
        focused.classList.contains("chip") &&
        focused.getAttribute("aria-expanded") === "false" &&
        focused.querySelector(".chip__tool") !== null,
    );
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(chip.getAttribute("aria-expanded")).toBe("true"),
    );

    // Find, and back to the chip.
    await user.keyboard("{Meta>}f{/Meta}");
    expect(document.activeElement).toBe(
      screen.getByRole("searchbox", { name: "Find in transcript" }),
    );
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(chip);

    // Export, and back to its button.
    const exporting = await tabTo(user, named("Export…"));
    await user.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Export as Markdown" });
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(exporting);

    // Tag the session from the transcript.
    await tabTo(user, named("Add a tag"));
    await user.keyboard("by-keyboard{Enter}");
    await transcript().findByRole("button", { name: "Remove tag by-keyboard" });

    // Settings and the sheet, each giving the focus back to the tag field.
    const field = document.activeElement;
    await user.keyboard("{Meta>},{/Meta}");
    await screen.findByRole("dialog", { name: "Settings" });
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(field);
    await user.keyboard("{Meta>}/{/Meta}");
    await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(field);

    // Esc in the search field clears the search, back to the list.
    await user.keyboard("{Meta>}k{/Meta}{Escape}");
    expect(
      await screen.findByRole("listbox", { name: "Sessions" }),
    ).toBeTruthy();

    expect(pointed()).toBe(0);
  });
});

describe("the session list by keyboard alone", () => {
  it("stars, tags and asks to remove the selected session, focus going back to the list", async () => {
    const pointed = watchPointer();
    const user = userEvent.setup();
    renderShell();
    await untilListed("Fix search ranking");
    const list = await tabTo(
      user,
      (focused) => focused.getAttribute("role") === "listbox",
    );
    await user.keyboard("{ArrowDown}");
    await waitFor(() =>
      expect(list.getAttribute("aria-activedescendant")).toBeTruthy(),
    );
    const selected = () =>
      list.querySelector<HTMLElement>("[aria-selected=true]")!;
    const title = selected().querySelector(".list-row__title")!.textContent!;

    // Star it from its menu; its row says so.
    await menuItem(user, "Star");
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(list);
    expect(
      await within(list).findByRole("option", {
        selected: true,
        name: /, starred(,|$)/,
      }),
    ).toBe(selected());

    // Tag it from its menu.
    await menuItem(user, "Tags…");
    await user.keyboard("{Enter}");
    const dialog = within(
      await screen.findByRole("dialog", { name: `Tags for “${title}”` }),
    );
    await tabTo(user, (focused) => dialog.queryByRole("combobox") === focused);
    await user.keyboard("kept{Enter}");
    await dialog.findByRole("button", { name: "Remove tag kept" });
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(list);

    // Delete asks to remove it; Esc keeps it.
    await user.keyboard("{Backspace}");
    await screen.findByRole("alertdialog", {
      name: `Remove “${title}” from Claudex History?`,
    });
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(document.activeElement).toBe(list);

    expect(pointed()).toBe(0);
  });
});
