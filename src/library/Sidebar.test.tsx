import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { BackendContext } from "../bridge";
import { createMockBackend } from "../bridge/mock";
import { AppShell } from "../shell/AppShell";

afterEach(cleanup);

function renderShell() {
  render(
    <BackendContext value={createMockBackend()}>
      <AppShell />
    </BackendContext>,
  );
}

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

    await user.click(item("quartz-app"));
    await untilListed(6);
    expect(item("quartz-app").getAttribute("aria-current")).toBe("page");
    const rows = screen.getAllByRole("option");
    expect(rows).toHaveLength(6);
    for (const row of rows) expect(row.textContent).toContain("quartz-app");
    const sources = rows.map(
      (row) => within(row).getByRole("img").getAttribute("aria-label") ?? "",
    );
    expect(new Set(sources)).toEqual(new Set(["Claude Code", "Codex"]));

    await user.click(item("/tmp/claudex-fixtures/gone-project"));
    await untilListed(2);
    expect(screen.getAllByRole("option").map((row) => row.textContent)).toEqual(
      [
        expect.stringContaining("Check the reader against odd records"),
        expect.stringContaining("Sketch a README"),
      ],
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
      await waitFor(() => {
        const rows = screen.getAllByRole("option");
        expect(rows).toHaveLength(Number(count));
        for (const row of rows) expect(row.textContent).toContain(name);
      });
    }
  });
});
