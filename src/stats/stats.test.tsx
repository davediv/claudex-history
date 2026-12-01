// The stats screen's spend views (FEAT-P4-007, US-35, US-36, D-41, D-57).
import {
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import EXPECTED from "../../fixtures/expected.json";
import { createMockBackend, mockData } from "../bridge/mock";
import { renderShell, sidebar } from "../test/shell";
import { formatTokens } from "../ui/spend";
import { dateOf, dayOf } from "../ui/time";
import { isPeriodDay, periodOf } from "./period";

/** Every token of the fixture corpus, of every kind of session. */
const ALL_TOKENS = EXPECTED.tokenTotals.all.total;

async function openStats(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await sidebar().findByRole("button", { name: "Stats" }));
  return within(await screen.findByRole("region", { name: "Stats" }));
}

async function allTime(
  user: ReturnType<typeof userEvent.setup>,
  stats: ReturnType<typeof within>,
) {
  await user.click(stats.getByRole("radio", { name: "All time" }));
  await stats.findByText(formatTokens(ALL_TOKENS));
}

/** Opens the chart's figures as a table, whose rows fill in then. */
async function openFigures(
  user: ReturnType<typeof userEvent.setup>,
  stats: ReturnType<typeof within>,
) {
  await user.click(stats.getByText("Figures as a table"));
}

/** The rows of the chart's figures table, without its header. */
function figureRows(stats: ReturnType<typeof within>): HTMLElement[] {
  const table = stats.getByRole("table", { name: /per (day|week|month)/ });
  return within(table).getAllByRole("row").slice(1);
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("the stats screen", () => {
  it("opens from the sidebar in the main area, and the library comes back", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openStats(user);
    expect(
      stats.getByRole("heading", { level: 2, name: "Stats" }),
    ).toBeTruthy();
    expect(
      sidebar()
        .getByRole("button", { name: "Stats" })
        .getAttribute("aria-current"),
    ).toBe("page");
    expect(screen.queryByRole("region", { name: "Transcript" })).toBeNull();

    await user.click(sidebar().getByRole("button", { name: /^All/ }));
    await screen.findByRole("region", { name: "Transcript" });
    expect(screen.queryByRole("region", { name: "Stats" })).toBeNull();
  });

  it("adds up every session's tokens, headless runs and subagents included, labelled as estimates", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openStats(user);
    await allTime(user, stats);
    expect(stats.getByText(/API-equivalent estimates/)).toBeTruthy();
    // The period's total cost, beside its tokens.
    const total = stats.getByText(formatTokens(ALL_TOKENS)).parentElement;
    expect(total?.textContent).toMatch(/ · \$[\d.,]+ est\.$/);
    // The unpriced model shows tokens only, with a note.
    expect(stats.getByRole("note").textContent).toBe(
      "fixture-unpriced-model has no price, so its tokens count and its cost does not.",
    );
  });

  it("splits by day, week or month, and by source or by model, with every figure as text", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openStats(user);
    await allTime(user, stats);
    expect(figureRows(stats)).toEqual([]);
    await openFigures(user, stats);
    const days = figureRows(stats).length;

    await user.click(stats.getByRole("radio", { name: "Month" }));
    await waitFor(() =>
      expect(stats.getByRole("table", { name: /per month/ })).toBeTruthy(),
    );
    const months = figureRows(stats);
    expect(months.length).toBeLessThan(days);
    // Each month's total adds to the period's.
    const total = months
      .map((row) => row.lastElementChild?.textContent ?? "")
      .map((text) => Number(text.replace(/[^\d]/g, "")))
      .reduce((sum, value) => sum + value, 0);
    expect(total).toBe(ALL_TOKENS);

    const legend = () =>
      within(stats.getByRole("list", { name: "Series" }))
        .getAllByRole("listitem")
        .map((item) => item.textContent);
    expect(legend()).toEqual(["Claude Code", "Codex"]);
    await user.click(stats.getByRole("radio", { name: "By model" }));
    expect(legend().sort()).toEqual(Object.keys(EXPECTED.tokensByModel).sort());

    await user.click(stats.getByRole("radio", { name: "Estimated cost" }));
    expect(
      within(figureRows(stats)[0]).getAllByRole("cell")[0].textContent,
    ).toMatch(/est\.$/);
    expect(
      stats.getByRole("img", { name: /^Estimated cost per month/ }),
    ).toBeTruthy();
  });

  it("ranks projects by tokens, with their estimated cost and sessions for the period", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openStats(user);
    await allTime(user, stats);
    const table = within(
      stats.getByRole("table", { name: "Spend per project" }),
    );
    const rows = table.getAllByRole("row").slice(1);
    const first = within(rows[0]).getAllByRole("cell");
    expect(within(rows[0]).getByRole("rowheader").textContent).toBe(
      "quartz-app",
    );
    const quartz = EXPECTED.sessions.filter(
      (session) => session.project === "quartz-app",
    );
    expect(first[0].textContent).toBe(
      String(quartz.filter((session) => session.tokens.total > 0).length),
    );
    expect(first[1].textContent).toBe(
      formatTokens(quartz.reduce((sum, s) => sum + s.tokens.total, 0)),
    );
    expect(first[2].textContent).toMatch(/est\.$/);
    const names = rows.map(
      (row) => within(row).getByRole("rowheader").textContent,
    );
    expect(names).toContain("harbor-cli");
  });

  it("says so when the period holds no usage", async () => {
    const user = userEvent.setup();
    renderShell();
    const stats = await openStats(user);
    await user.click(stats.getByRole("radio", { name: "Dates" }));
    await user.type(stats.getByLabelText("From"), "2020-01-01");
    await user.type(stats.getByLabelText("To"), "2020-01-31");
    expect(await stats.findByText("No usage in this period")).toBeTruthy();
  });

  it("asks only for real days from 1970 on, whichever way round they are typed", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const usageStats = vi.spyOn(backend, "usageStats");
    renderShell(backend);
    const stats = await openStats(user);
    await user.click(stats.getByRole("radio", { name: "Dates" }));
    const from = stats.getByLabelText("From") as HTMLInputElement;
    // A year half typed shows as typed, and is not asked for.
    fireEvent.change(from, { target: { value: "0002-01-01" } });
    expect(from.value).toBe("0002-01-01");
    fireEvent.change(stats.getByLabelText("To"), {
      target: { value: "2020-01-31" },
    });
    fireEvent.change(from, { target: { value: "2020-03-01" } });
    await waitFor(() =>
      expect(usageStats).toHaveBeenLastCalledWith({
        bucket: "day",
        from: "2020-01-31",
        to: "2020-03-01",
      }),
    );
    expect(
      usageStats.mock.calls.filter(([query]) => query.from === "0002-01-01"),
    ).toEqual([]);
  });

  it("marks the figures partial while the index is still building", async () => {
    const user = userEvent.setup();
    renderShell(
      createMockBackend({
        indexStatus: { ...mockData.indexStatus, running: true },
      }),
    );
    const stats = await openStats(user);
    expect(await stats.findByText("These figures are partial")).toBeTruthy();
  });
});

describe("the points a period is split into", () => {
  it("pads the whole period, but past the cap starts at the first usage", async () => {
    const backend = createMockBackend();
    const week = await backend.usageStats({
      bucket: "day",
      from: "2026-11-20",
      to: "2026-11-30",
    });
    // Every day of the period is a point, those without usage empty.
    expect(week.points.map((point) => point.start)).toEqual(
      Array.from({ length: 11 }, (_, at) => `2026-11-${String(20 + at)}`),
    );
    const far = await backend.usageStats({
      bucket: "day",
      from: "0002-11-01",
      to: null,
    });
    expect(far.points.length).toBeLessThanOrEqual(1_200);
    expect(far.points[0].spend.tokens.input).toBeGreaterThan(0);
    expect(far.summary.spend.tokens).toEqual(
      (await backend.usageStats({ bucket: "day", from: null, to: null }))
        .summary.spend.tokens,
    );
  });
});

describe("the period", () => {
  it("covers the last days up to today, a year by month, or all time", () => {
    const today = new Date(2026, 11, 2);
    const none = { from: null, to: null };
    expect(periodOf("7d", none, today)).toEqual({
      from: "2026-11-26",
      to: "2026-12-02",
    });
    expect(periodOf("30d", none, today).from).toBe("2026-11-03");
    expect(periodOf("12m", none, today).from).toBe("2026-01-01");
    expect(periodOf("all", none, today)).toEqual(none);
    expect(periodOf("custom", { from: "2026-10-01", to: null }, today)).toEqual(
      { from: "2026-10-01", to: null },
    );
    expect(
      periodOf("custom", { from: "2026-10-31", to: "2026-10-01" }, today),
    ).toEqual({ from: "2026-10-01", to: "2026-10-31" });
  });

  it("starts or ends only on a real day from 1970 on", () => {
    expect(isPeriodDay("2026-02-28")).toBe(true);
    expect(isPeriodDay("1970-01-01")).toBe(true);
    expect(isPeriodDay("2026-02-30")).toBe(false);
    expect(isPeriodDay("1969-12-31")).toBe(false);
    expect(isPeriodDay("0202-11-24")).toBe(false);
    expect(isPeriodDay("20261-11-24")).toBe(false);
    expect(isPeriodDay("")).toBe(false);
  });

  it("is given in every day, week or month of it, the empty ones included", async () => {
    const backend = createMockBackend();
    const starts = async (
      bucket: "day" | "week" | "month",
      from: string | null,
      to: string | null,
    ) =>
      (await backend.usageStats({ bucket, from, to })).points.map(
        (point) => point.start,
      );
    // From the Monday of its first day's week to that of its last day's.
    expect(await starts("week", "2020-11-04", "2020-11-26")).toEqual([
      "2020-11-02",
      "2020-11-09",
      "2020-11-16",
      "2020-11-23",
    ]);
    const empty = await backend.usageStats({
      bucket: "month",
      from: "2020-09-15",
      to: "2020-11-02",
    });
    expect(empty.points.map((point) => point.start)).toEqual([
      "2020-09-01",
      "2020-10-01",
      "2020-11-01",
    ]);
    expect(empty.points[0].spend.cost).toBe(0);
    // Without bounds, from the first usage to the last, none left out.
    const all = await starts("day", null, null);
    expect(all.length).toBeGreaterThan(1);
    for (let at = 1; at < all.length; at += 1) {
      const next = dateOf(all[at - 1]);
      next.setDate(next.getDate() + 1);
      expect(all[at]).toBe(dayOf(next));
    }
  });
});
