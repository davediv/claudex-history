// The session list's actions by keyboard alone (UI-P5-001, NFR-12): its
// menu by Shift-F10, star, tags and remove, focus going back to the list
// after each. Kept apart from shortcuts.test.tsx, whose transcript layout
// stub fires scroll events inside React's updates and holds back the menu
// that opening here renders; this list needs no transcript laid out.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { renderShell, untilListed } from "../test/shell";

beforeEach(() => localStorage.clear());
afterEach(cleanup);

type User = ReturnType<typeof userEvent.setup>;

/** Tabs forward until `found` holds for the focus. */
async function tabTo(user: User, found: (focused: Element) => boolean) {
  for (let stops = 0; stops < 400; stops += 1) {
    const focused = document.activeElement;
    if (focused && found(focused)) return focused as HTMLElement;
    await user.tab();
  }
  throw new Error("Tab never reached it");
}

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

describe("the session list by keyboard alone", () => {
  it("stars, tags and asks to remove the selected session, focus going back to the list", async () => {
    let pointed = 0;
    const point = () => (pointed += 1);
    for (const kind of ["pointerdown", "mousedown", "contextmenu"]) {
      document.addEventListener(kind, point, true);
    }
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

    // Star it from its menu.
    await menuItem(user, "Star");
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(list);
    await waitFor(() =>
      expect(
        within(selected()).getByRole("img", { name: "Starred", hidden: true }),
      ),
    );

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

    for (const kind of ["pointerdown", "mousedown", "contextmenu"]) {
      document.removeEventListener(kind, point, true);
    }
    expect(pointed).toBe(0);
  });
});
