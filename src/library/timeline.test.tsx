// A project as one timeline (FEAT-P4-001, US-26, D-54, D-57).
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
import type { SessionRow } from "../bridge/generated/SessionRow";
import { createMockBackend, mockData } from "../bridge/mock";
import { renderShell, stubTranscriptLayout } from "../test/shell";
import { formatCost } from "../ui/spend";
import { dayLabel, groupByDay } from "./timeline";

function sidebarItem(name: string): HTMLElement {
  const sidebar = screen.getByRole("navigation", { name: "Sidebar" });
  return within(sidebar)
    .getAllByRole("button")
    .find(
      (button) => button.querySelector(".sidebar__label")?.textContent === name,
    ) as HTMLElement;
}

function timeline() {
  return within(screen.getByRole("region", { name: "Timeline" }));
}

function rows(): HTMLElement[] {
  return screen.queryByRole("region", { name: "Timeline" })
    ? timeline().queryAllByRole("button")
    : [];
}

async function openProject(
  user: ReturnType<typeof userEvent.setup>,
  name: string,
) {
  await waitFor(() => expect(sidebarItem(name)).toBeTruthy());
  await user.click(sidebarItem(name));
  return screen.findByRole("heading", { level: 2, name });
}

/** Every fixture token of the project `name`, of every kind of session. */
function projectTokens(name: string): number {
  return EXPECTED.sessions
    .filter((session) => session.project === name)
    .reduce((sum, session) => sum + session.tokens.total, 0);
}

beforeEach(() => {
  localStorage.clear();
  stubTranscriptLayout();
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("a project's timeline", () => {
  it("heads it with the remote, the sessions by source and the estimated cost of every session", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    renderShell(backend);
    const id = mockData.projects.find((p) => p.name === "quartz-app")!.id;
    await openProject(user, "quartz-app");
    const header = await backend.projectTimeline("mine", id);
    expect(header.usage.spend.tokens).toBeTruthy();
    const total =
      header.usage.spend.tokens.input +
      header.usage.spend.tokens.cacheRead +
      header.usage.spend.tokens.cacheWrite +
      header.usage.spend.tokens.output;
    // Headless and Subagent sessions count in the cost (D-57), priced as
    // the core prices them (its test holds it to the same figure).
    expect(total).toBe(projectTokens("quartz-app"));
    expect(header.usage.spend.cost).toBeCloseTo(0.380256, 9);

    expect(
      screen.getByText("https://example.com/fixtures/quartz-app.git"),
    ).toBeTruthy();
    const counts = await screen.findByText(/^6 sessions · /);
    expect(counts.textContent).toBe(
      `6 sessions · 3 Claude Code · 3 Codex · ${formatCost(header.usage.spend.cost!)}`,
    );
    expect(counts.getAttribute("title")).toContain("API-equivalent estimate");

    // Everything lists more sessions; the cost already counted them.
    await user.click(screen.getByRole("radio", { name: "Everything" }));
    await screen.findByText(/^8 sessions · /);
    expect(
      screen
        .getByText(/^8 sessions · /)
        .textContent?.endsWith(formatCost(header.usage.spend.cost!)),
    ).toBe(true);
  });

  it("interleaves both sources under day headings, each row with its badge, title, branch and time", async () => {
    const user = userEvent.setup();
    renderShell();
    await openProject(user, "quartz-app");
    await waitFor(() => expect(rows()).toHaveLength(6));
    const headings = timeline().getAllByRole("heading", { level: 3 });
    expect(headings.length).toBeGreaterThan(0);
    const sources = rows().map(
      (row) =>
        within(row)
          .getByRole("img", { hidden: true })
          .getAttribute("aria-label") ?? "",
    );
    expect(new Set(sources)).toEqual(new Set(["Claude Code", "Codex"]));
    const main = rows().find((row) =>
      row.textContent?.includes("Fix search ranking"),
    )!;
    expect(main.textContent).toContain("main");
    expect(main.querySelector("time")).toBeTruthy();
  });

  it("narrows to one branch and opens a session's transcript", async () => {
    const user = userEvent.setup();
    renderShell();
    await openProject(user, "quartz-app");
    await waitFor(() => expect(rows()).toHaveLength(6));
    const branch = screen.getByRole("combobox", { name: "Branch" });
    expect(
      within(branch)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["All branches", "feature/search", "main"]);
    await user.selectOptions(branch, "feature/search");
    await waitFor(() => expect(rows()).toHaveLength(2));
    for (const row of rows())
      expect(row.textContent).toContain("feature/search");

    await user.click(rows()[0]);
    const title = rows()[0].querySelector(".timeline__title")?.textContent;
    await screen.findByRole("heading", { level: 2, name: title! });
    expect(rows()[0].getAttribute("aria-current")).toBe("true");
  });

  it("lists a project whose folder is gone by its recorded path and opens it the same way", async () => {
    const user = userEvent.setup();
    renderShell();
    await openProject(user, "/tmp/claudex-fixtures/gone-project");
    await waitFor(() => expect(rows()).toHaveLength(2));
    await user.click(rows()[0]);
    await screen.findByRole("heading", {
      level: 2,
      name: "Check the reader against odd records",
    });
  });
});

describe("a timeline's rows", () => {
  it("have the list's context menu, and Cmd+Enter resumes one", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    const setStarred = vi.spyOn(backend, "setStarred");
    const resumeSession = vi.spyOn(backend, "resumeSession");
    renderShell(backend);
    await openProject(user, "quartz-app");
    await waitFor(() => expect(rows()).toHaveLength(6));
    const main = () =>
      rows().find((row) => row.textContent?.includes("Fix search ranking"))!;

    fireEvent.contextMenu(main(), { clientX: 40, clientY: 80 });
    expect(
      screen.getAllByRole("menuitem").map((item) => item.textContent),
    ).toEqual([
      "Star",
      "Tags…",
      "Resume",
      "Open in desktop app",
      "Copy resume command",
      "Remove from Claudex History…",
    ]);
    await user.click(screen.getByRole("menuitem", { name: "Star" }));
    expect(setStarred).toHaveBeenCalledWith(
      "claudeCode",
      "c1a0de00-0000-4000-8000-000000000001",
      true,
    );
    // The rows are read again, so the menu offers to take the star away.
    await waitFor(() => {
      fireEvent.contextMenu(main(), { clientX: 40, clientY: 80 });
      expect(screen.getByRole("menuitem", { name: "Unstar" })).toBeTruthy();
    });
    await user.keyboard("{Escape}");

    main().focus();
    await user.keyboard("{Meta>}{Enter}{/Meta}");
    await waitFor(() =>
      expect(resumeSession).toHaveBeenCalledWith(
        "claudeCode",
        "c1a0de00-0000-4000-8000-000000000001",
      ),
    );
    expect(await screen.findByText("Resumed in your terminal.")).toBeTruthy();
  });

  it("open their menu from the keyboard, and give focus back once it closes", async () => {
    const user = userEvent.setup();
    renderShell();
    await openProject(user, "quartz-app");
    await waitFor(() => expect(rows()).toHaveLength(6));
    const main = rows().find((row) =>
      row.textContent?.includes("Fix search ranking"),
    )!;
    expect(main.getAttribute("aria-haspopup")).toBe("menu");

    main.focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(document.activeElement).toBe(
      screen.getByRole("menuitem", { name: "Star" }),
    );
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(main);

    // A dialog the menu opened gives focus back to the row too.
    await user.keyboard("{Shift>}{F10}{/Shift}");
    await user.click(screen.getByRole("menuitem", { name: "Tags…" }));
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Done" }),
    );
    expect(document.activeElement).toBe(main);
  });
});

describe("grouping by day", () => {
  const row = (id: string, lastActive: string | null): SessionRow => ({
    ...mockData.library[0],
    id,
    lastActive,
  });

  it("says Today, Yesterday, then the date, in local time", () => {
    const now = new Date(2026, 11, 2, 9, 30);
    const days = groupByDay(
      [
        row("a", new Date(2026, 11, 2, 8, 0).toISOString()),
        row("b", new Date(2026, 11, 2, 0, 5).toISOString()),
        row("c", new Date(2026, 11, 1, 23, 55).toISOString()),
        row("d", new Date(2026, 10, 24, 12, 0).toISOString()),
        row("e", new Date(2025, 8, 14, 12, 0).toISOString()),
        row("f", null),
      ],
      now,
    );
    expect(
      days.map((day) => [day.label, day.rows.map((row) => row.id)]),
    ).toEqual([
      ["Today", ["a", "b"]],
      ["Yesterday", ["c"]],
      ["Tue, Nov 24", ["d"]],
      ["Sep 14, 2025", ["e"]],
      ["Undated", ["f"]],
    ]);
    expect(dayLabel(new Date(2026, 11, 2, 23, 59), now)).toBe("Today");
  });
});
