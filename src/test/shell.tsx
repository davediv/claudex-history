// What tests of the whole window share: the shell rendered on a backend,
// the layout jsdom does not do, so the transcript's rows render, and ways to
// find the list's rows and the sidebar.
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { expect, vi } from "vitest";

import { type Backend, BackendContext } from "../bridge";
import { createMockBackend, type MockBackend } from "../bridge/mock";
import { AppShell } from "../shell/AppShell";

/** Renders the main window on `backend`, the mock unless given, and returns it. */
export function renderShell<B extends Backend = MockBackend>(backend?: B): B {
  const used = backend ?? (createMockBackend() as unknown as B);
  render(
    <BackendContext value={used}>
      <AppShell />
    </BackendContext>,
  );
  return used;
}

/** The list's row titled `title`, if it is on screen. */
export function option(title: string): HTMLElement | undefined {
  return screen
    .queryAllByRole("option")
    .find(
      (row) => row.querySelector(".list-row__title")?.textContent === title,
    );
}

/** The list's row titled `title`, once it is on screen. */
export async function untilListed(title: string): Promise<HTMLElement> {
  await waitFor(() => expect(option(title)).toBeTruthy());
  return option(title) as HTMLElement;
}

/** Queries within the main window's sidebar. */
export function sidebar() {
  return within(screen.getByRole("navigation", { name: "Sidebar" }));
}

/** Heights jsdom does not lay out: a transcript's viewport, and a row's. */
function height(this: HTMLElement): number {
  return this.classList.contains("transcript__scroller") ? 800 : 60;
}

/**
 * Stubs the layout the transcript's virtualizer measures: heights, widths
 * and a scroller as tall as its rows, until `vi.restoreAllMocks()`; and
 * scrolling that follows the virtualizer's requests, which jsdom lacks, for
 * the rest of the run.
 */
export function stubTranscriptLayout(): void {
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
  HTMLElement.prototype.scrollTo = function (
    this: HTMLElement,
    options?: ScrollToOptions | number,
  ) {
    if (typeof options === "object") this.scrollTop = options.top ?? 0;
    fireEvent.scroll(this);
  } as typeof HTMLElement.prototype.scrollTo;
}
