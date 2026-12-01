// The stats screen's activity view (FEAT-P4-008, US-37, D-60).
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import EXPECTED from "../../fixtures/expected.json";
import { renderShell } from "../test/shell";
import { cellsOf } from "./heatmap";

/** The fixture corpus's sessions, and what the person typed in them. */
const SESSIONS = EXPECTED.sessions.length;
const PROMPTS = EXPECTED.sessions.reduce(
  (sum, session) => sum + session.messages.person,
  0,
);

async function openActivity(user: ReturnType<typeof userEvent.setup>) {
  const sidebar = within(screen.getByRole("navigation", { name: "Sidebar" }));
  await user.click(await sidebar.findByRole("button", { name: "Stats" }));
  const stats = within(await screen.findByRole("region", { name: "Stats" }));
  await user.click(stats.getByRole("radio", { name: "Activity" }));
  await user.click(stats.getByRole("radio", { name: "All time" }));
  await stats.findByText(`${PROMPTS} prompts`);
  return stats;
}

/** The heatmap's day cells, with their exact counts. */
function cells(stats: ReturnType<typeof within>): Element[] {
  return [
    ...stats
      .getByRole("group", { name: /per day, a cell per day/ })
      .querySelectorAll("rect[data-day]"),
  ];
}

beforeEach(() => localStorage.clear());
afterEach(cleanup);

describe("the activity view", () => {
  it("counts every session and every typed prompt, context left out", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openActivity(user);
    expect(stats.getByText(`${SESSIONS} sessions`)).toBeTruthy();
    expect(stats.getByText(`${PROMPTS} prompts`)).toBeTruthy();
    // The cells add up to the same, a day each.
    const counts = cells(stats).map((cell) => {
      const label = cell.getAttribute("aria-label") ?? "";
      const [, sessions, prompts] =
        /: (\d+) sessions?, (\d+) prompts?$/.exec(label) ?? [];
      return { sessions: Number(sessions), prompts: Number(prompts) };
    });
    expect(counts.reduce((sum, day) => sum + day.sessions, 0)).toBe(SESSIONS);
    expect(counts.reduce((sum, day) => sum + day.prompts, 0)).toBe(PROMPTS);
  });

  it("shows sessions or prompts per day as a heatmap, switchable", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openActivity(user);
    const shades = () =>
      cells(stats).map((cell) => cell.getAttribute("class") ?? "");
    const prompts = shades();
    expect(prompts.some((shade) => shade.endsWith("--4"))).toBe(true);
    await user.click(stats.getByRole("radio", { name: "Sessions" }));
    expect(
      stats.getByRole("group", { name: /^Sessions per day/ }),
    ).toBeTruthy();
    expect(shades()).not.toEqual(prompts);
  });

  it("shows a day's exact counts when it is focused, and arrows move between days", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openActivity(user);
    const all = cells(stats);
    const busy = all.find((cell) =>
      /[1-9]\d* prompts?$/.test(cell.getAttribute("aria-label") ?? ""),
    ) as SVGRectElement;
    busy.focus();
    await waitFor(() =>
      expect(
        stats
          .getAllByRole("status")
          .some(
            (status) => status.textContent === busy.getAttribute("aria-label"),
          ),
      ).toBe(true),
    );
    // Only one cell is a tab stop; the arrows move it.
    expect(
      all.filter((cell) => cell.getAttribute("tabindex") === "0"),
    ).toHaveLength(1);
    await user.keyboard("{ArrowDown}");
    const next = all[all.indexOf(busy) + 1];
    expect(document.activeElement).toBe(next);
  });

  it("names the busiest hours and days in local time", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openActivity(user);
    expect(
      stats.getByText(/^Busiest hours: \d{2}:00–\d{2}:00 \(\d+ prompts?\)/),
    ).toBeTruthy();
    expect(
      stats.getByText(/^Busiest days: \w+day \(\d+ prompts?\)/),
    ).toBeTruthy();
    const hours = within(
      stats.getByRole("list", { name: "Prompts by hour of the day" }),
    ).getAllByRole("listitem");
    expect(hours).toHaveLength(24);
    const total = hours
      .map((bar) =>
        Number(
          /(\d+) prompts?$/.exec(bar.getAttribute("aria-label") ?? "")?.[1],
        ),
      )
      .reduce((sum, count) => sum + count, 0);
    expect(total).toBe(PROMPTS);
    expect(
      within(
        stats.getByRole("list", { name: "Prompts by day of the week" }),
      ).getAllByRole("listitem"),
    ).toHaveLength(7);
  });
});

describe("the heatmap's layout", () => {
  it("lays the period's days in weeks from Monday, shaded by share of the busiest", () => {
    const laid = cellsOf(
      [
        { day: "2026-11-24", sessions: 1, prompts: 8 },
        { day: "2026-11-26", sessions: 2, prompts: 2 },
      ],
      { from: "2026-11-22", to: "2026-11-30" },
      "prompts",
    );
    expect(laid.map((cell) => cell.day)).toEqual([
      "2026-11-22",
      "2026-11-23",
      "2026-11-24",
      "2026-11-25",
      "2026-11-26",
      "2026-11-27",
      "2026-11-28",
      "2026-11-29",
      "2026-11-30",
    ]);
    // Sunday 22 Nov ends the first week; Monday 23 Nov starts the next.
    expect(laid[0]).toMatchObject({ week: 0, weekday: 6, level: 0 });
    expect(laid[1]).toMatchObject({ week: 1, weekday: 0 });
    expect(laid[2]).toMatchObject({ prompts: 8, level: 4 });
    expect(laid[4]).toMatchObject({ prompts: 2, level: 1 });
    expect(laid.at(-1)).toMatchObject({ week: 2, weekday: 0 });
    expect(cellsOf([], { from: null, to: null }, "sessions")).toEqual([]);
  });

  it("lays out a long period's last five years of weeks, up to its end", () => {
    const laid = cellsOf(
      [
        { day: "1990-06-01", sessions: 1, prompts: 9 },
        { day: "2026-11-24", sessions: 1, prompts: 2 },
      ],
      { from: "1970-01-01", to: "2026-11-30" },
      "prompts",
    );
    // Monday 30 Nov starts the 260th week; the first is a whole one.
    expect(laid.at(-1)).toMatchObject({ day: "2026-11-30", week: 259 });
    expect(laid[0]).toMatchObject({ week: 0, weekday: 0 });
    expect(laid).toHaveLength(259 * 7 + 1);
    // Shaded by the busiest day it shows.
    expect(laid.find((cell) => cell.day === "2026-11-24")).toMatchObject({
      prompts: 2,
      level: 4,
    });
  });
});
