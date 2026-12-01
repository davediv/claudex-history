// The stats screen's spend views (FEAT-P4-007, US-35, US-36, D-41, D-57).
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import EXPECTED from "../../fixtures/expected.json";
import { createMockBackend, mockData } from "../bridge/mock";
import { renderShell } from "../test/shell";
import { formatTokens } from "../ui/spend";
import { bucketsOf, bucketStart, periodOf } from "./period";

/** Every token of the fixture corpus, of every kind of session. */
const ALL_TOKENS = EXPECTED.tokenTotals.all.total;

function sidebar() {
  return within(screen.getByRole("navigation", { name: "Sidebar" }));
}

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

/** The rows of the chart's figures table, without its header. */
function figureRows(stats: ReturnType<typeof within>): HTMLElement[] {
  const table = stats.getByRole("table", { name: /per (day|week|month)/ });
  return within(table).getAllByRole("row").slice(1);
}

beforeEach(() => localStorage.clear());
afterEach(cleanup);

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
  });

  it("spreads the bars across every day, week or month of it, the empty ones included", () => {
    expect(bucketStart("week", "2026-11-26")).toBe("2026-11-23");
    expect(bucketStart("month", "2026-11-26")).toBe("2026-11-01");
    expect(
      bucketsOf("week", { from: "2026-11-02", to: "2026-11-20" }, [
        "2026-11-09",
      ]),
    ).toEqual(["2026-11-02", "2026-11-09", "2026-11-16"]);
    expect(
      bucketsOf("month", { from: null, to: null }, [
        "2026-09-01",
        "2026-11-01",
      ]),
    ).toEqual(["2026-09-01", "2026-10-01", "2026-11-01"]);
    expect(bucketsOf("day", { from: null, to: null }, [])).toEqual([]);
  });
});
