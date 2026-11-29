import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { AppShell } from "./AppShell";
import { DEFAULT_LAYOUT, LIST, loadLayout, resize, SIDEBAR } from "./layout";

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
  it("shows the search field, sidebar, list and detail panes", () => {
    render(<AppShell />);
    expect(screen.getByRole("searchbox", { name: "Search" })).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Sidebar" })).toBeTruthy();
    expect(screen.getByRole("region", { name: "Sessions" })).toBeTruthy();
    expect(screen.getByRole("region", { name: "Transcript" })).toBeTruthy();
    expect(screen.getByText("No sessions yet")).toBeTruthy();
  });

  it("resizes panes by dragging their dividers, within their limits", () => {
    render(<AppShell />);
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
    render(<AppShell />);
    const list = divider("Resize session list");
    fireEvent.keyDown(list, { key: "ArrowRight" });
    expect(list.getAttribute("aria-valuenow")).toBe(String(LIST.initial + 16));
    fireEvent.keyDown(list, { key: "Home" });
    expect(list.getAttribute("aria-valuenow")).toBe(String(LIST.min));
  });

  it("collapses and expands the sidebar by its button and by Ctrl+Cmd+S", async () => {
    const user = userEvent.setup();
    render(<AppShell />);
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

  it("moves focus with Tab from the sidebar to the list to the detail pane", async () => {
    const user = userEvent.setup();
    render(<AppShell />);
    const sidebarItems = screen
      .getByRole("navigation", { name: "Sidebar" })
      .querySelectorAll("button");
    sidebarItems[sidebarItems.length - 1].focus();

    await user.tab();
    expect(document.activeElement).toBe(
      screen.getByRole("region", { name: "Sessions" }),
    );
    await user.tab();
    expect(document.activeElement).toBe(
      screen.getByRole("region", { name: "Transcript" }),
    );
  });

  it("restores the pane widths and sidebar state after a relaunch", async () => {
    const first = render(<AppShell />);
    drag(divider("Resize sidebar"), 30);
    drag(divider("Resize session list"), 60);
    await userEvent.click(screen.getByRole("button", { name: "Hide sidebar" }));
    first.unmount();

    render(<AppShell />);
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

describe("the shell layout", () => {
  it("keeps the detail pane at its minimum when the window is narrow", () => {
    const narrow = resize(DEFAULT_LAYOUT, "list", 600, 900);
    expect(narrow.list).toBe(900 - DEFAULT_LAYOUT.sidebar - 360);
    const tooNarrow = resize(DEFAULT_LAYOUT, "list", 600, 500);
    expect(tooNarrow.list).toBe(LIST.min);
  });

  it("falls back to the default layout when the saved one is unreadable", () => {
    localStorage.setItem("claudex.layout", "{not json");
    expect(loadLayout()).toEqual(DEFAULT_LAYOUT);
    localStorage.setItem("claudex.layout", JSON.stringify({ sidebar: 9_999 }));
    expect(loadLayout()).toEqual({ ...DEFAULT_LAYOUT, sidebar: SIDEBAR.max });
  });
});
