// Narrowing a search with chips and typed operators (FEAT-P3-004, US-17).
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { renderShell } from "../test/shell";

beforeEach(() => localStorage.clear());
afterEach(cleanup);

function field(): HTMLInputElement {
  return screen.getByRole("searchbox", { name: "Search" }) as HTMLInputElement;
}

function chips(): string[] {
  return [...document.querySelectorAll(".search-chip .chip__label")].map(
    (chip) => chip.textContent ?? "",
  );
}

/** The sources of the sessions the results list. */
function resultSources(): string[] {
  const results = screen.getByRole("listbox", { name: "Search results" });
  return within(results)
    .getAllByRole("group")
    .map(
      (group) =>
        within(group)
          .getAllByRole("img", { hidden: true })[0]
          .getAttribute("aria-label") ?? "",
    );
}

async function focusSearch(user: ReturnType<typeof userEvent.setup>) {
  await screen.findByText("Fix search ranking");
  await user.keyboard("{Meta>}k{/Meta}");
}

describe("search chips", () => {
  it("come from a typed operator, and narrow the results to it", async () => {
    const user = userEvent.setup();
    renderShell();
    await focusSearch(user);
    await user.keyboard("source:codex cobalt heron");
    expect(chips()).toEqual(["source:codex"]);
    expect(field().value).toBe("cobalt heron");
    await waitFor(() => expect(resultSources().length).toBeGreaterThan(0));
    expect(new Set(resultSources())).toEqual(new Set(["Codex"]));
  });

  it("are added from the menu, with project values suggested from the index", async () => {
    const user = userEvent.setup();
    renderShell();
    await focusSearch(user);
    await user.click(screen.getByRole("button", { name: "Add a filter" }));
    await user.click(screen.getByRole("menuitem", { name: "Project" }));
    expect(field().value).toBe("project:");
    await user.keyboard("qua");
    const suggestions = await screen.findByRole("listbox", {
      name: "Suggestions",
    });
    await user.click(
      within(suggestions).getByRole("option", { name: "project:quartz-app" }),
    );
    expect(chips()).toEqual(["project:quartz-app"]);
    expect(field().value).toBe("");

    // A chip's own button takes it off, and the field keeps the keys.
    await user.click(
      screen.getByRole("button", { name: "Remove project:quartz-app" }),
    );
    expect(chips()).toEqual([]);
    expect(document.activeElement).toBe(field());
  });

  it("have a menu its button opens and closes, and Esc gives focus back to", async () => {
    const user = userEvent.setup();
    renderShell();
    await focusSearch(user);
    const add = screen.getByRole("button", { name: "Add a filter" });
    await user.click(add);
    expect(screen.getByRole("menu", { name: "Add a filter" })).toBeTruthy();
    expect(add.getAttribute("aria-expanded")).toBe("true");
    await user.click(add);
    expect(screen.queryByRole("menu")).toBeNull();
    expect(add.getAttribute("aria-expanded")).toBe("false");

    await user.click(add);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(add);
  });

  it("refuse an invalid date inline, making no chip", async () => {
    const user = userEvent.setup();
    renderShell();
    await focusSearch(user);
    await user.keyboard("before:2026-13 ");
    expect((await screen.findByRole("alert")).textContent).toContain(
      "is not a date",
    );
    expect(chips()).toEqual([]);
    expect(field().getAttribute("aria-invalid")).toBe("true");
  });

  it("combine, name themselves when nothing matches, and come off with Backspace", async () => {
    const user = userEvent.setup();
    renderShell();
    await focusSearch(user);
    await user.keyboard("source:codex project:harbor-cli cobalt");
    expect(chips()).toEqual(["source:codex", "project:harbor-cli"]);
    expect(
      await screen.findByText(/Filtered by source:codex, project:harbor-cli/),
    ).toBeTruthy();

    // At the start of the field, Backspace takes the last chip off.
    field().setSelectionRange(0, 0);
    await user.keyboard("{Backspace}");
    expect(chips()).toEqual(["source:codex"]);
    await waitFor(() => expect(resultSources().length).toBeGreaterThan(0));
  });

  it("filter the session list when there is no query", async () => {
    const user = userEvent.setup();
    renderShell();
    await focusSearch(user);
    const list = () => screen.getByRole("listbox", { name: "Sessions" });
    const before = within(list()).getAllByRole("option").length;
    await user.keyboard("source:codex ");
    expect(chips()).toEqual(["source:codex"]);
    await waitFor(() =>
      expect(within(list()).getAllByRole("option").length).toBeLessThan(before),
    );
    for (const option of within(list()).getAllByRole("option")) {
      expect(
        within(option)
          .getByRole("img", { hidden: true })
          .getAttribute("aria-label"),
      ).toBe("Codex");
    }
  });

  it("leave an unknown operator as search text", async () => {
    const user = userEvent.setup();
    renderShell();
    await focusSearch(user);
    await user.keyboard("lang:rust cobalt");
    expect(chips()).toEqual([]);
    expect(field().value).toBe("lang:rust cobalt");
  });
});
