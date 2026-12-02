import { cleanup, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { createMockBackend } from "../bridge/mock";
import { renderShell } from "../test/shell";
import {
  DEFAULT_LAYOUT,
  LIST,
  loadLayout,
  resize,
  SIDEBAR,
  toggleSidebar,
} from "./layout";

beforeEach(() => localStorage.clear());
afterEach(cleanup);

function divider(name: string): HTMLElement {
  return screen.getByRole("separator", { name });
}

function drag(element: HTMLElement, by: number) {
  fireEvent.pointerDown(element, { clientX: 500, pointerId: 1 });
  fireEvent.pointerMove(element, { clientX: 500 + by, pointerId: 1 });
  fireEvent.pointerUp(element, { clientX: 500 + by, pointerId: 1 });
}

describe("the app shell", () => {
  it("shows the search field, sidebar, list and detail panes", async () => {
    renderShell();
    expect(screen.getByRole("searchbox", { name: "Search" })).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Sidebar" })).toBeTruthy();
    expect(screen.getByRole("region", { name: "Sessions" })).toBeTruthy();
    expect(screen.getByRole("region", { name: "Transcript" })).toBeTruthy();
    expect(await screen.findByText("Fix search ranking")).toBeTruthy();
    expect(screen.getByText("No session open")).toBeTruthy();
  });

  it("resizes panes by dragging their dividers, within their limits", () => {
    renderShell();
    const sidebar = divider("Resize sidebar");
    drag(sidebar, 40);
    expect(sidebar.getAttribute("aria-valuenow")).toBe(
      String(SIDEBAR.initial + 40),
    );
    drag(sidebar, 1_000);
    expect(sidebar.getAttribute("aria-valuenow")).toBe(String(SIDEBAR.max));
    drag(sidebar, -1_000);
    expect(sidebar.getAttribute("aria-valuenow")).toBe(String(SIDEBAR.min));

    const list = divider("Resize session list");
    drag(list, -1_000);
    expect(list.getAttribute("aria-valuenow")).toBe(String(LIST.min));
  });

  it("resizes a focused divider with the arrow keys", () => {
    renderShell();
    const list = divider("Resize session list");
    fireEvent.keyDown(list, { key: "ArrowRight" });
    expect(list.getAttribute("aria-valuenow")).toBe(String(LIST.initial + 16));
    fireEvent.keyDown(list, { key: "Home" });
    expect(list.getAttribute("aria-valuenow")).toBe(String(LIST.min));
  });

  it("collapses and expands the sidebar by its button and by Ctrl+Cmd+S", async () => {
    const user = userEvent.setup();
    renderShell();
    const toggle = screen.getByRole("button", { name: "Hide sidebar" });
    expect(toggle.getAttribute("aria-expanded")).toBe("true");

    await user.click(toggle);
    expect(screen.queryByRole("navigation", { name: "Sidebar" })).toBeNull();
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(toggle.getAttribute("aria-label")).toBe("Show sidebar");

    await user.keyboard("{Control>}{Meta>}s{/Meta}{/Control}");
    expect(screen.getByRole("navigation", { name: "Sidebar" })).toBeTruthy();

    await user.keyboard("{Control>}{Meta>}s{/Meta}{/Control}");
    expect(screen.queryByRole("navigation", { name: "Sidebar" })).toBeNull();
  });

  it("moves focus with Tab from the sidebar to the list to the detail pane, by each divider", async () => {
    const user = userEvent.setup();
    renderShell();
    await screen.findByText("Fix search ranking");
    const sidebarItems = screen
      .getByRole("navigation", { name: "Sidebar" })
      .querySelectorAll("button");
    sidebarItems[sidebarItems.length - 1].focus();

    await user.tab();
    expect(document.activeElement).toBe(divider("Resize sidebar"));
    await user.tab();
    expect(document.activeElement).toBe(
      screen.getByRole("radio", { name: "Mine" }),
    );
    await user.tab();
    expect(document.activeElement).toBe(
      screen.getByRole("listbox", { name: "Sessions" }),
    );
    await user.tab();
    expect(document.activeElement).toBe(divider("Resize session list"));
    await user.tab();
    expect(document.activeElement).toBe(
      screen.getByRole("region", { name: "Transcript" }),
    );
  });

  it("reaches a divider by Tab and resizes its pane with the arrow keys", async () => {
    const user = userEvent.setup();
    renderShell();
    await screen.findByText("Fix search ranking");
    screen.getByRole("listbox", { name: "Sessions" }).focus();

    await user.tab();
    const list = divider("Resize session list");
    expect(document.activeElement).toBe(list);
    expect(list.getAttribute("role")).toBe("separator");
    await user.keyboard("{ArrowRight}");
    expect(list.getAttribute("aria-valuenow")).toBe(String(LIST.initial + 16));
  });

  it("restores the pane widths and sidebar state after a relaunch", async () => {
    renderShell();
    drag(divider("Resize sidebar"), 30);
    drag(divider("Resize session list"), 60);
    await userEvent.click(screen.getByRole("button", { name: "Hide sidebar" }));
    cleanup();

    renderShell();
    expect(screen.queryByRole("navigation", { name: "Sidebar" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Show sidebar" }));
    expect(divider("Resize sidebar").getAttribute("aria-valuenow")).toBe(
      String(SIDEBAR.initial + 30),
    );
    expect(divider("Resize session list").getAttribute("aria-valuenow")).toBe(
      String(LIST.initial + 60),
    );
  });
});

describe("the app shell's library", () => {
  it("shows why the library could not be opened", async () => {
    renderShell(createMockBackend({ libraryProblem: "The library is newer." }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("can't open its library");
    expect(alert.textContent).toContain("The library is newer.");
  });

  it("shows no notice when the library is open", async () => {
    renderShell();
    await screen.findByText("Fix search ranking");
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("the shell layout", () => {
  it("keeps each pane within its limits and returns the same layout when nothing changes", () => {
    expect(resize(DEFAULT_LAYOUT, "list", 10_000).list).toBe(LIST.max);
    expect(resize(DEFAULT_LAYOUT, "sidebar", 0).sidebar).toBe(SIDEBAR.min);
    const atMax = resize(DEFAULT_LAYOUT, "list", LIST.max);
    expect(resize(atMax, "list", LIST.max + 50)).toBe(atMax);
  });

  it("toggles the sidebar", () => {
    expect(toggleSidebar(DEFAULT_LAYOUT).sidebarCollapsed).toBe(true);
    expect(toggleSidebar(toggleSidebar(DEFAULT_LAYOUT))).toEqual(
      DEFAULT_LAYOUT,
    );
  });

  it("falls back to the default layout when the saved one is unreadable", () => {
    localStorage.setItem("claudex.layout", "{not json");
    expect(loadLayout()).toEqual(DEFAULT_LAYOUT);
    localStorage.setItem("claudex.layout", JSON.stringify({ sidebar: 9_999 }));
    expect(loadLayout()).toEqual({ ...DEFAULT_LAYOUT, sidebar: SIDEBAR.max });
  });
});
