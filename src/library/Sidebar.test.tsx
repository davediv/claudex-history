import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { renderShell } from "../test/shell";

afterEach(cleanup);

function sidebar(): HTMLElement {
  return screen.getByRole("navigation", { name: "Sidebar" });
}

/** The sidebar's projects, each as its name and count. */
function projects(): string[][] {
  const list = within(sidebar()).getByRole("list", { name: "Projects" });
  return within(list)
    .getAllByRole("button")
    .map((item) => [
      item.querySelector(".sidebar__label")?.textContent ?? "",
      item.querySelector(".meta")?.textContent ?? "",
    ]);
}

function item(name: string): HTMLElement {
  return within(sidebar()).getByRole("button", {
    name: new RegExp(`^${name}`),
  });
}

async function untilListed(count: number) {
  await screen.findByText(`${count} sessions`);
}

/** The rows of the project timeline on screen. */
function timelineRows(): HTMLElement[] {
  const timeline = screen.queryByLabelText("Timeline");
  return timeline ? within(timeline).queryAllByRole("button") : [];
}

describe("the sidebar's projects", () => {
  it("lists All and every project by recent activity, counted under Mine", async () => {
    renderShell();
    await within(sidebar()).findByText("quartz-app");
    expect(item("All").textContent).toBe("All13");
    expect(item("All").getAttribute("aria-current")).toBe("page");
    expect(projects()).toEqual([
      ["quartz-app", "6"],
      ["scratch-notes", "1"],
      ["/tmp/claudex-fixtures/gone-project", "2"],
      ["harbor-cli", "4"],
    ]);
  });

  it("follows the Mine · Headless · Everything filter", async () => {
    const user = userEvent.setup();
    renderShell();
    await within(sidebar()).findByText("quartz-app");
    await user.click(screen.getByRole("radio", { name: "Everything" }));
    await within(sidebar()).findByText("17");
    expect(projects()).toEqual([
      ["quartz-app", "8"],
      ["scratch-notes", "3"],
      ["/tmp/claudex-fixtures/gone-project", "2"],
      ["harbor-cli", "4"],
    ]);
    await user.click(screen.getByRole("radio", { name: "Headless runs" }));
    await within(sidebar()).findByText("4", { selector: ".meta" });
    expect(projects().map(([, count]) => count)).toEqual(["2", "2", "0", "0"]);
  });

  it("narrows the list to a project's sessions from both sources, and All shows everything", async () => {
    const user = userEvent.setup();
    renderShell();
    await untilListed(13);

    // A project shows as its timeline (FEAT-P4-001).
    await user.click(item("quartz-app"));
    await screen.findByRole("heading", { level: 2, name: "quartz-app" });
    expect(item("quartz-app").getAttribute("aria-current")).toBe("page");
    await waitFor(() => expect(timelineRows()).toHaveLength(6));
    const sources = timelineRows().map(
      (row) =>
        within(row)
          .getByRole("img", { hidden: true })
          .getAttribute("aria-label") ?? "",
    );
    expect(new Set(sources)).toEqual(new Set(["Claude Code", "Codex"]));

    await user.click(item("/tmp/claudex-fixtures/gone-project"));
    await screen.findByRole("heading", {
      level: 2,
      name: "/tmp/claudex-fixtures/gone-project",
    });
    await waitFor(() =>
      expect(timelineRows().map((row) => row.textContent)).toEqual([
        expect.stringContaining("Check the reader against odd records"),
        expect.stringContaining("Sketch a README"),
      ]),
    );

    await user.click(item("All"));
    await untilListed(13);
  });

  it("counts match the rows a project lists", async () => {
    const user = userEvent.setup();
    renderShell();
    await within(sidebar()).findByText("quartz-app");
    for (const [name, count] of projects()) {
      await user.click(item(name));
      await screen.findByRole("heading", { level: 2, name });
      await waitFor(() => expect(timelineRows()).toHaveLength(Number(count)));
    }
  });
});
