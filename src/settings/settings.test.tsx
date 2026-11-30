import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { BackendContext } from "../bridge";
import type { Settings } from "../bridge/generated/Settings";
import {
  createMockBackend,
  DEFAULT_SETTINGS,
  type MockBackend,
} from "../bridge/mock";
import { AppShell } from "../shell/AppShell";
import { cachedTheme } from "./theme";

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

function renderShell(settings?: Partial<Settings>): MockBackend {
  const backend = createMockBackend({ settings });
  render(
    <BackendContext value={backend}>
      <AppShell />
    </BackendContext>,
  );
  return backend;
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
    renderShell();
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
    renderShell();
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
    const backend = renderShell();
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
    renderShell();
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
    renderShell({ theme: "light" });
    await waitFor(() => expect(theme()).toBe("light"));
    await openSettings();
    expect(
      screen.getByRole("radio", { name: "Light" }).getAttribute("aria-checked"),
    ).toBe("true");
  });

  it("follows a change made in another window", async () => {
    const backend = renderShell();
    await waitFor(() => expect(theme()).toBe("dark"));
    act(() =>
      backend.emit("settings", { ...DEFAULT_SETTINGS, theme: "light" }),
    );
    expect(theme()).toBe("light");
  });

  it("pauses indexing, which the library shows until it is resumed", async () => {
    const user = userEvent.setup();
    const backend = renderShell();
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
    expect(await screen.findByText("Indexing paused")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Resume" }));
    await waitFor(() =>
      expect(screen.queryByText("Indexing paused")).toBeNull(),
    );
  });

  it("rebuilds the index, which the library follows while it runs", async () => {
    const user = userEvent.setup();
    renderShell();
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
    const backend = renderShell();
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
    const backend = renderShell();
    await screen.findByRole("searchbox", { name: "Search" });
    await waitFor(() => {
      act(() => backend.emit("show", "settings"));
      expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
    });
  });

  it("says when a choice could not be saved, and keeps the theme", async () => {
    const user = userEvent.setup();
    const backend = renderShell();
    await openSettings();
    backend.fail("updateSettings", "The library database failed.");
    await user.click(screen.getByRole("radio", { name: "Light" }));
    expect(
      await screen.findByText("The library database failed."),
    ).toBeTruthy();
    expect(theme()).toBe("dark");
  });
});
