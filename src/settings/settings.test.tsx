import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Settings } from "../bridge/generated/Settings";
import {
  createMockBackend,
  DEFAULT_SETTINGS,
  type MockBackend,
  mockData,
} from "../bridge/mock";
import { cachedTheme } from "./theme";
import { currentHotkey, renderShell, tabTo } from "../test/shell";

/** A stand-in for macOS's appearance, which a test can switch. */
function stubAppearance(light: boolean) {
  const listeners = new Set<() => void>();
  const query = {
    matches: light,
    addEventListener: (_: string, listener: () => void) =>
      listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) =>
      listeners.delete(listener),
  };
  vi.stubGlobal("matchMedia", () => query);
  return {
    set(next: boolean) {
      query.matches = next;
      for (const listener of listeners) listener();
    },
    listening: () => listeners.size,
  };
}

function renderWith(settings?: Partial<Settings>): MockBackend {
  return renderShell(createMockBackend({ settings }));
}

const theme = () => document.documentElement.dataset.theme;

async function openSettings() {
  await userEvent.keyboard("{Meta>},{/Meta}");
  return screen.findByRole("dialog", { name: "Settings" });
}

beforeEach(() => {
  localStorage.clear();
  delete document.documentElement.dataset.theme;
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("the settings screen", () => {
  it("opens with Cmd+, and closes with Esc, returning focus to where it was", async () => {
    const user = userEvent.setup();
    renderWith();
    const search = screen.getByRole("searchbox", { name: "Search" });
    await user.click(search);

    const dialog = await openSettings();
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(screen.getByRole("region", { name: "Appearance" })).toBeTruthy();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
    expect(document.activeElement).toBe(search);
  });

  it("opens from its button too, and keeps Tab within it", async () => {
    const user = userEvent.setup();
    renderWith();
    const button = screen.getByRole("button", { name: "Settings" });
    await user.click(button);
    const dialog = screen.getByRole("dialog", { name: "Settings" });
    for (let step = 0; step < 6; step++) {
      await user.tab();
      expect(dialog.contains(document.activeElement)).toBe(true);
    }
    await user.click(screen.getByRole("button", { name: "Close settings" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(button);
  });

  it("starts in dark on a fresh install, and a theme chosen restyles the interface and is saved", async () => {
    const user = userEvent.setup();
    const backend = renderWith();
    await openSettings();
    const dark = await screen.findByRole("radio", { name: "Dark" });
    await waitFor(() => expect(dark.getAttribute("aria-checked")).toBe("true"));
    expect(theme()).toBe("dark");

    await user.click(screen.getByRole("radio", { name: "Light" }));
    await waitFor(() => expect(theme()).toBe("light"));
    expect(
      screen.getByRole("radio", { name: "Light" }).getAttribute("aria-checked"),
    ).toBe("true");
    await expect(backend.settings()).resolves.toMatchObject({
      theme: "light",
    });
    expect(cachedTheme()).toBe("light");
  });

  it("follows macOS's appearance while matching the system, without a relaunch", async () => {
    const appearance = stubAppearance(false);
    const user = userEvent.setup();
    renderWith();
    await openSettings();
    await user.click(screen.getByRole("radio", { name: "Match system" }));
    await waitFor(() => expect(theme()).toBe("dark"));

    act(() => appearance.set(true));
    expect(theme()).toBe("light");
    act(() => appearance.set(false));
    expect(theme()).toBe("dark");

    await user.click(screen.getByRole("radio", { name: "Light" }));
    await waitFor(() => expect(appearance.listening()).toBe(0));
    act(() => appearance.set(false));
    expect(theme()).toBe("light");
  });

  it("restores the chosen theme on the next launch", async () => {
    renderWith({ theme: "light" });
    await waitFor(() => expect(theme()).toBe("light"));
    await openSettings();
    expect(
      screen.getByRole("radio", { name: "Light" }).getAttribute("aria-checked"),
    ).toBe("true");
  });

  it("follows a change made in another window", async () => {
    const backend = renderWith();
    await waitFor(() => expect(theme()).toBe("dark"));
    act(() =>
      backend.emit("settings", { ...DEFAULT_SETTINGS, theme: "light" }),
    );
    expect(theme()).toBe("light");
  });

  it("pauses indexing, which the library shows until it is resumed", async () => {
    const user = userEvent.setup();
    const backend = renderWith();
    await openSettings();
    const paused = screen.getByRole("switch", { name: "Paused" });
    await waitFor(() =>
      expect((paused as HTMLInputElement).disabled).toBe(false),
    );
    await user.click(paused);
    await expect(backend.settings()).resolves.toMatchObject({
      indexingPaused: true,
    });
    await user.keyboard("{Escape}");
    // The line under the list says so; its live region says it too.
    const line = { selector: ".index-progress__line" };
    expect(await screen.findByText("Indexing paused", line)).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Resume" }));
    await waitFor(() =>
      expect(screen.queryByText("Indexing paused", line)).toBeNull(),
    );
  });

  it("rebuilds the index, which the library follows while it runs", async () => {
    const user = userEvent.setup();
    renderWith();
    await openSettings();
    await user.click(screen.getByRole("button", { name: "Rebuild index" }));
    expect(
      await screen.findByRole("button", { name: "Rebuilding…" }),
    ).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(
      await screen.findByRole("progressbar", { name: /Indexing sessions/ }),
    ).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("progressbar")).toBeNull(), {
      timeout: 2_000,
    });
  });

  it("leaves launch at login off on a fresh install, and turns it on when asked", async () => {
    const user = userEvent.setup();
    const backend = renderWith();
    await openSettings();
    const login = screen.getByRole("switch", { name: "Open at login" });
    await waitFor(() =>
      expect((login as HTMLInputElement).disabled).toBe(false),
    );
    expect((login as HTMLInputElement).checked).toBe(false);
    await user.click(login);
    await expect(backend.settings()).resolves.toMatchObject({
      launchAtLogin: true,
    });
  });

  it("opens when the menu bar menu asks for it", async () => {
    const backend = renderWith();
    await screen.findByRole("searchbox", { name: "Search" });
    await waitFor(() => {
      act(() => backend.emit("show", "settings"));
      expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
    });
  });

  it("says when a choice could not be saved, and keeps the theme", async () => {
    const user = userEvent.setup();
    const backend = renderWith();
    await openSettings();
    backend.fail("updateSettings", "The library database failed.");
    await user.click(screen.getByRole("radio", { name: "Light" }));
    expect(
      await screen.findByText("The library database failed."),
    ).toBeTruthy();
    expect(theme()).toBe("dark");
  });
});

/** The settings screen with a session removed and a project excluded, so
 * each of Privacy's lists holds one. */
async function openFullSettings() {
  const backend = renderWith();
  const [row] = mockData.library;
  const [project] = mockData.projects;
  if (!row || !project) throw new Error("the mock corpus has sessions");
  await backend.removeSession(row.source, row.id);
  await backend.excludeProject(project.id);
  const dialog = await openSettings();
  // Every control is ready once the settings have loaded.
  await waitFor(() =>
    expect(
      (screen.getByRole("switch", { name: "Paused" }) as HTMLInputElement)
        .disabled,
    ).toBe(false),
  );
  await within(dialog).findByRole("button", { name: /^Restore / });
  await within(dialog).findByRole("button", { name: /^Include / });
  await waitFor(() =>
    expect(within(dialog).queryByText("Measuring…")).toBeNull(),
  );
  return { backend, dialog: within(dialog), element: dialog };
}

/** The controls in `root` a Tab can stop on: each radio group once. */
function tabStops(root: HTMLElement): HTMLElement[] {
  return [
    ...root.querySelectorAll<HTMLElement>("button, input, [tabindex]"),
  ].filter(
    (element) =>
      element.tabIndex >= 0 &&
      !(element as HTMLButtonElement).disabled &&
      element !== root,
  );
}

describe("the settings screen's controls", () => {
  it("holds every control the PRD lists for settings (US-43)", async () => {
    const { dialog } = await openFullSettings();
    const section = (name: string) =>
      within(dialog.getByRole("region", { name }));

    // Theme.
    section("Appearance").getByRole("radiogroup", { name: "Theme" });
    // Hotkey, launch at login, and the terminal for Resume.
    const general = section("General");
    general.getByRole("switch", { name: "Open at login" });
    expect(currentHotkey(dialog.getByRole("region", { name: "General" }))).toBe(
      "⌥⇧Space",
    );
    general.getByRole("button", { name: "Change…" });
    general.getByRole("radiogroup", { name: "Terminal" });
    // Stores and extra folders.
    const folders = section("Folders");
    folders.getByRole("list", { name: "Stores found" });
    folders.getByRole("button", { name: "Add folder…" });
    // Pause indexing and Rebuild index.
    const indexing = section("Indexing");
    indexing.getByRole("switch", { name: "Paused" });
    indexing.getByRole("button", { name: "Rebuild index" });
    // The archive switch, its sizes and purge.
    const archive = section("Archive");
    archive.getByRole("switch", { name: "On" });
    archive.getByText("Space used");
    archive.getByRole("button", { name: "Purge archive…" });
    // Removed sessions and excluded projects.
    const privacy = section("Privacy");
    within(privacy.getByRole("list", { name: "Removed sessions" })).getByRole(
      "button",
      { name: /^Restore / },
    );
    within(privacy.getByRole("list", { name: "Excluded projects" })).getByRole(
      "button",
      { name: /^Include / },
    );
    // The update check.
    const updates = section("Updates");
    updates.getByRole("switch", { name: "Automatically" });
    updates.getByRole("button", { name: "Check now" });
    // Copy diagnostics.
    section("Diagnostics").getByRole("button", { name: "Copy diagnostics" });
  });

  it("reaches every control by Tab alone, and operates them by key", async () => {
    const user = userEvent.setup();
    const { backend, dialog, element } = await openFullSettings();
    const stops = tabStops(element);
    expect(stops.length).toBeGreaterThan(15);

    // Tab goes round every stop and comes back to the first.
    const reached = new Set<Element>();
    for (let step = 0; step < stops.length * 2; step++) {
      await user.tab();
      const focused = document.activeElement;
      expect(element.contains(focused)).toBe(true);
      if (focused) reached.add(focused);
    }
    const missed = stops.filter((stop) => !reached.has(stop));
    expect(
      missed.map((stop) => stop.getAttribute("aria-label") ?? stop.textContent),
    ).toEqual([]);

    // The theme by arrow key, a switch by Space, a button by Enter.
    const focusOn = (target: HTMLElement) =>
      tabTo(user, (focused) => focused === target, stops.length * 2);
    await focusOn(dialog.getByRole("radio", { name: "Dark" }));
    await user.keyboard("{ArrowRight}");
    await waitFor(() => expect(theme()).toBe("light"));
    await focusOn(dialog.getByRole("switch", { name: "Automatically" }));
    await user.keyboard(" ");
    await expect(backend.settings()).resolves.toMatchObject({
      updateCheck: false,
    });
    await focusOn(dialog.getByRole("button", { name: "Copy diagnostics" }));
    await user.keyboard("{Enter}");
    await dialog.findByText(/Diagnostics copied/);
    await expect(navigator.clipboard.readText()).resolves.toContain(
      "Claudex History diagnostics",
    );
  });
});
