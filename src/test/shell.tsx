// What tests of the whole window share: the shell, the quick-search panel
// or any part of them rendered on a backend, the layout jsdom does not do,
// so the transcript's rows render, ways to find the list's rows, its count,
// the sidebar's items, the search field, a row's source and the hotkey
// shown, and ways to search, to open a session and to tab to a control.
import { render, screen, waitFor, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";
import type { ReactNode } from "react";
import { expect, vi } from "vitest";

import { type Backend, BackendContext } from "../bridge";
import { createMockBackend, type MockBackend } from "../bridge/mock";
import { QuickSearch } from "../panel/QuickSearch";
import { AppShell } from "../shell/AppShell";

/** Renders `ui` on `backend`, the mock unless given, and returns it. */
export function renderOn<B extends Backend = MockBackend>(
  ui: ReactNode,
  backend?: B,
): B {
  const used = backend ?? (createMockBackend() as unknown as B);
  render(<BackendContext value={used}>{ui}</BackendContext>);
  return used;
}

/** Renders the main window on `backend`, the mock unless given, and returns it. */
export function renderShell<B extends Backend = MockBackend>(backend?: B): B {
  return renderOn(<AppShell />, backend);
}

/**
 * Renders the quick-search panel, a window of its own, on `backend`, the
 * mock unless given, and returns it.
 */
export function renderPanel<B extends Backend = MockBackend>(backend?: B): B {
  return renderOn(<QuickSearch />, backend);
}

/** The title a row of the list shows. */
function titleOf(row: HTMLElement): string {
  return row.querySelector(".list-row__title")?.textContent ?? "";
}

/** The list's row titled `title`, if it is on screen. */
export function option(title: string): HTMLElement | undefined {
  return screen.queryAllByRole("option").find((row) => titleOf(row) === title);
}

/** The list's row titled `title`, once it is on screen. */
export async function untilListed(title: string): Promise<HTMLElement> {
  await waitFor(() => expect(option(title)).toBeTruthy());
  return option(title) as HTMLElement;
}

/** The titles of the list's rows on screen, in order. */
export function listedTitles(): string[] {
  return screen.queryAllByRole("option").map(titleOf);
}

/** Waits until the list says it holds `count` sessions. */
export async function untilCounted(count: number): Promise<void> {
  await screen.findByText(`${count.toLocaleString("en-US")} sessions`);
}

/** The search field, of the main window or of the quick-search panel. */
export function searchField(): HTMLInputElement {
  return screen.getByRole("searchbox", { name: "Search" }) as HTMLInputElement;
}

/**
 * Focuses the main window's search field with Cmd+K, as a keyboard would,
 * once the mock's library is listed.
 */
export async function focusSearch(user: UserEvent): Promise<void> {
  await untilListed("Fix search ranking");
  await user.keyboard("{Meta>}k{/Meta}");
  expect(document.activeElement).toBe(searchField());
}

/** Types `text` into the main window's search field, focused with Cmd+K. */
export async function searchFor(user: UserEvent, text: string): Promise<void> {
  await focusSearch(user);
  await user.keyboard(text);
}

/**
 * Opens the list's session titled `title`, waits for its transcript's
 * messages, and returns queries within the transcript.
 */
export async function openSession(user: UserEvent, title: string) {
  await user.click(await untilListed(title));
  const transcript = await screen.findByRole("region", { name: "Transcript" });
  await within(transcript).findByRole("heading", { level: 2, name: title });
  await waitFor(() => expect(transcript.querySelector("article")).toBeTruthy());
  return within(transcript);
}

/**
 * The quick-search hotkey the hotkey setting in `container` shows, as macOS
 * writes it ("⌥⇧Space"), or NO_HOTKEY's words; null when no hotkey setting is
 * there.
 */
export function currentHotkey(container: ParentNode = document): string | null {
  const keys = container.querySelector(".hotkey__current .keys");
  return (
    (keys?.querySelector("[aria-hidden=true]") ?? keys)?.textContent ?? null
  );
}

/** Queries within the main window's sidebar. */
export function sidebar() {
  return within(screen.getByRole("navigation", { name: "Sidebar" }));
}

/**
 * The sidebar's item labelled `name`, such as a project, if it is on
 * screen. Its accessible name holds its count too, so it is found by label.
 */
export function sidebarItem(name: string): HTMLElement | undefined {
  return sidebar()
    .queryAllByRole("button")
    .find(
      (button) => button.querySelector(".sidebar__label")?.textContent === name,
    );
}

/** The sidebar's item labelled `name`, once it is on screen. */
export async function untilSidebarItem(name: string): Promise<HTMLElement> {
  await waitFor(() => expect(sidebarItem(name)).toBeTruthy());
  return sidebarItem(name) as HTMLElement;
}

/**
 * The source `element`'s badge names: its first image's label, found even
 * where the badge is hidden, in a row whose name says its source in words.
 */
export function badgeSource(element: HTMLElement): string {
  return (
    within(element)
      .getAllByRole("img", { hidden: true })[0]
      ?.getAttribute("aria-label") ?? ""
  );
}

/**
 * Tabs forward, as a keyboard would, until `found` holds for the focus, and
 * returns what has it. Gives up after `limit` stops.
 */
export async function tabTo(
  user: UserEvent,
  found: (focused: Element) => boolean,
  limit = 400,
): Promise<HTMLElement> {
  for (let stops = 0; stops < limit; stops += 1) {
    const focused = document.activeElement;
    if (focused && found(focused)) return focused as HTMLElement;
    await user.tab();
  }
  throw new Error("Tab never reached it");
}

/**
 * Whether `element` is named `name`: by its label, the `<label>` around it,
 * or its text. A predicate for `tabTo`.
 */
export const named = (name: string) => (element: Element) =>
  (element.getAttribute("aria-label") ??
    element.closest("label")?.textContent ??
    element.textContent) === name;

/**
 * Stubs the layout the transcript's virtualizer measures, until
 * `vi.restoreAllMocks()`: heights, widths, a scroller as tall as its rows,
 * and scrolling that follows the virtualizer's requests, which jsdom lacks.
 * As in a browser, the scroll event comes after the request, not within it,
 * and only when the scroller moved. A row is 60 pixels tall, and the
 * viewport as tall as `viewport` says when measured, 800 pixels unless given.
 */
export function stubTranscriptLayout({
  viewport = () => 800,
}: { viewport?: () => number } = {}): void {
  // The virtualizer sizes the viewport by its client box and each row by
  // its offset box.
  function height(this: HTMLElement): number {
    return this.classList.contains("transcript__scroller") ? viewport() : 60;
  }
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
    height,
  );
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(
    height,
  );
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(600);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(600);
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(
    function (this: HTMLElement) {
      const rows = this.firstElementChild as HTMLElement | null;
      return parseInt(rows?.style.height ?? "", 10) || 0;
    },
  );
  // jsdom gives elements no scrollTo to spy on: one that does nothing, as
  // its window's does, which restoring the spy below leaves in place.
  if (!("scrollTo" in HTMLElement.prototype)) {
    Element.prototype.scrollTo = () => undefined;
  }
  vi.spyOn(HTMLElement.prototype, "scrollTo").mockImplementation(function (
    this: HTMLElement,
    options?: ScrollToOptions | number,
  ) {
    const from = this.scrollTop;
    if (typeof options === "object") this.scrollTop = options.top ?? 0;
    if (this.scrollTop === from) return;
    setTimeout(() => this.dispatchEvent(new Event("scroll")), 0);
  } as typeof HTMLElement.prototype.scrollTo);
}
