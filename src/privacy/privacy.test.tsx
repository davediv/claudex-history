import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { BackendContext } from "../bridge";
import { createMockBackend, type MockBackend, mockData } from "../bridge/mock";
import { AppShell } from "../shell/AppShell";

beforeEach(() => localStorage.clear());
afterEach(cleanup);

const TITLE = "Fix search ranking";

function renderShell(backend: MockBackend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <AppShell />
    </BackendContext>,
  );
  return backend;
}

function option(title: string): HTMLElement | undefined {
  return screen
    .queryAllByRole("option")
    .find(
      (row) => row.querySelector(".list-row__title")?.textContent === title,
    );
}

async function untilListed(title: string) {
  await waitFor(() => expect(option(title)).toBeTruthy());
  return option(title) as HTMLElement;
}

async function openRemovedSessions(user: ReturnType<typeof userEvent.setup>) {
  await user.keyboard("{Meta>},{/Meta}");
  return screen.findByRole("region", { name: "Privacy" });
}

describe("removing a session", () => {
  it("asks first from the row's context menu, then takes it out of the library", async () => {
    const user = userEvent.setup();
    const backend = renderShell();
    fireEvent.contextMenu(await untilListed(TITLE), {
      clientX: 40,
      clientY: 80,
    });
    await user.click(
      screen.getByRole("menuitem", { name: "Remove from Claudex History…" }),
    );

    const confirm = screen.getByRole("alertdialog", {
      name: `Remove “${TITLE}” from Claudex History?`,
    });
    expect(confirm.textContent).toContain("with its 2 subagents");
    expect(confirm.textContent).toContain("not touched");
    expect(confirm.textContent).toContain("restore it from Settings");
    expect(document.activeElement).toBe(
      within(confirm).getByRole("button", { name: "Cancel" }),
    );
    await user.click(within(confirm).getByRole("button", { name: "Remove" }));

    await waitFor(() => expect(option(TITLE)).toBeUndefined());
    expect(screen.queryByRole("alertdialog")).toBeNull();
    const removed = await backend.removedSessions();
    expect(removed.map((entry) => entry.title)).toEqual([TITLE]);
  });

  it("asks with Delete on the selected row, and Esc keeps it", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.click(await untilListed(TITLE));
    screen.getByRole("listbox", { name: "Sessions" }).focus();
    await user.keyboard("{Delete}");
    expect(screen.getByRole("alertdialog")).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(option(TITLE)).toBeTruthy();
  });

  it("is offered in the transcript's header, and closes the transcript", async () => {
    const user = userEvent.setup();
    renderShell();
    await user.click(await untilListed(TITLE));
    await user.click(
      await screen.findByRole("button", {
        name: "Remove from Claudex History",
      }),
    );
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: "Remove",
      }),
    );
    expect(await screen.findByText("No session open")).toBeTruthy();
    await waitFor(() => expect(option(TITLE)).toBeUndefined());
  });

  it("is listed in Settings and restored from there", async () => {
    const user = userEvent.setup();
    const backend = renderShell();
    await untilListed(TITLE);
    const row = mockData.library.find((entry) => entry.title === TITLE)!;
    await backend.removeSession(row.source, row.id);
    await waitFor(() => expect(option(TITLE)).toBeUndefined());

    const privacy = await openRemovedSessions(user);
    const list = await within(privacy).findByRole("list", {
      name: "Removed sessions",
    });
    expect(list.textContent).toContain(TITLE);
    await user.click(
      within(list).getByRole("button", { name: `Restore ${TITLE}` }),
    );
    await waitFor(() => expect(within(privacy).queryByRole("list")).toBeNull());
    expect(
      within(privacy).getByText("No session has been removed."),
    ).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(await untilListed(TITLE)).toBeTruthy();
  });

  it("says a session whose source is gone cannot be restored, before and after", async () => {
    const user = userEvent.setup();
    const library = mockData.library.map((row) =>
      row.title === TITLE ? { ...row, state: "sourceDeleted" as const } : row,
    );
    renderShell(createMockBackend({ library }));
    fireEvent.contextMenu(await untilListed(TITLE));
    await user.click(screen.getByRole("menuitem"));
    const confirm = screen.getByRole("alertdialog");
    expect(confirm.textContent).toContain(
      "Its source file is already gone, so once removed it cannot be restored.",
    );
    await user.click(within(confirm).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(option(TITLE)).toBeUndefined());

    const privacy = await openRemovedSessions(user);
    const list = await within(privacy).findByRole("list", {
      name: "Removed sessions",
    });
    expect(list.textContent).toContain(
      "Cannot be restored: its source file is gone",
    );
    expect(within(list).queryByRole("button", { name: /Restore/ })).toBeNull();
  });

  it("shows a removal that fails, and keeps the session", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    backend.fail("removeSession", "The library database failed.");
    renderShell(backend);
    fireEvent.contextMenu(await untilListed(TITLE));
    await user.click(screen.getByRole("menuitem"));
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: "Remove",
      }),
    );
    expect(
      await within(screen.getByRole("alertdialog")).findByText(
        "The library database failed.",
      ),
    ).toBeTruthy();
    expect(option(TITLE)).toBeTruthy();
  });
});

function sidebarProject(name: string): HTMLElement | undefined {
  const sidebar = screen.getByRole("navigation", { name: "Sidebar" });
  return within(sidebar)
    .queryAllByRole("button")
    .find(
      (button) => button.querySelector(".sidebar__label")?.textContent === name,
    );
}

describe("excluding a project", () => {
  const QUARTZ = mockData.projects.find((p) => p.name === "quartz-app")!;
  const inQuartz = mockData.library.filter(
    (row) => row.projectId === QUARTZ.id,
  );

  it("asks first from the project's context menu, naming the copies it deletes", async () => {
    const user = userEvent.setup();
    renderShell();
    await waitFor(() => expect(sidebarProject("quartz-app")).toBeTruthy());
    fireEvent.contextMenu(sidebarProject("quartz-app")!, {
      clientX: 20,
      clientY: 200,
    });
    await user.click(
      screen.getByRole("menuitem", { name: "Exclude project…" }),
    );

    const confirm = screen.getByRole("alertdialog", {
      name: "Exclude “quartz-app” from Claudex History?",
    });
    await waitFor(() =>
      expect(confirm.textContent).toContain(
        `copies of ${inQuartz.length} sessions in this project will be deleted`,
      ),
    );
    expect(confirm.textContent).toContain("a subfolder or worktree included");
    expect(document.activeElement).toBe(
      within(confirm).getByRole("button", { name: "Cancel" }),
    );
    await user.click(within(confirm).getByRole("button", { name: "Exclude" }));

    await waitFor(() => expect(sidebarProject("quartz-app")).toBeUndefined());
    for (const row of inQuartz) {
      if (row.title) expect(option(row.title)).toBeUndefined();
    }
  });

  it("opens the menu from the keyboard, and returns to All when the open project goes", async () => {
    const user = userEvent.setup();
    renderShell();
    await waitFor(() => expect(sidebarProject("quartz-app")).toBeTruthy());
    await user.click(sidebarProject("quartz-app")!);
    expect(sidebarProject("quartz-app")!.getAttribute("aria-current")).toBe(
      "page",
    );
    await user.keyboard("{Shift>}{F10}{/Shift}");
    await user.click(
      screen.getByRole("menuitem", { name: "Exclude project…" }),
    );
    const confirm = screen.getByRole("alertdialog");
    await waitFor(() =>
      expect(
        (
          within(confirm).getByRole("button", {
            name: "Exclude",
          }) as HTMLButtonElement
        ).disabled,
      ).toBe(false),
    );
    await user.click(within(confirm).getByRole("button", { name: "Exclude" }));
    await waitFor(() => expect(sidebarProject("quartz-app")).toBeUndefined());
    expect(sidebarProject("All")!.getAttribute("aria-current")).toBe("page");
  });

  it("is listed in Settings and included again from there", async () => {
    const user = userEvent.setup();
    const backend = renderShell();
    await waitFor(() => expect(sidebarProject("quartz-app")).toBeTruthy());
    await backend.excludeProject(QUARTZ.id);
    await waitFor(() => expect(sidebarProject("quartz-app")).toBeUndefined());

    const privacy = await openRemovedSessions(user);
    const list = await within(privacy).findByRole("list", {
      name: "Excluded projects",
    });
    expect(list.textContent).toContain(QUARTZ.root);
    await user.click(
      within(list).getByRole("button", { name: "Include quartz-app" }),
    );
    expect(
      await within(privacy).findByText("No project is excluded."),
    ).toBeTruthy();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(sidebarProject("quartz-app")).toBeTruthy());
  });
});
