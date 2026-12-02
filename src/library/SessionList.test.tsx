import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { BackendContext, sessionKey } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { SessionRow } from "../bridge/generated/SessionRow";
import {
  createMockBackend,
  MOCK_PICKED_FOLDER,
  type MockBackend,
  mockData,
} from "../bridge/mock";
import { AppShell } from "../shell/AppShell";
import { SessionList } from "./SessionList";

afterEach(cleanup);

/** The list with its filter and selection held as the shell holds them. */
function Harness() {
  const [filter, setFilter] = useState<SessionFilter>("mine");
  const [selected, setSelected] = useState<SessionRow | null>(null);
  return (
    <SessionList
      filter={filter}
      onFilterChange={setFilter}
      selected={selected && sessionKey(selected)}
      onSelect={setSelected}
    />
  );
}

function renderList(backend: MockBackend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <Harness />
    </BackendContext>,
  );
  return backend;
}

function options(): HTMLElement[] {
  return screen.queryAllByRole("option");
}

function titles(): string[] {
  return options().map(
    (option) => option.querySelector(".list-row__title")?.textContent ?? "",
  );
}

async function untilListed(count: number) {
  await screen.findByText(`${count.toLocaleString("en-US")} sessions`);
}

/** `count` generated sessions, newest first, a minute apart. */
function generated(count: number, from = 0): SessionRow[] {
  return Array.from({ length: count }, (_, at) => {
    const n = from + at;
    return {
      source: n % 2 ? "codex" : "claudeCode",
      id: `generated-${n}`,
      kind: "mine",
      title: `Generated session ${n}`,
      folder: "/work/app",
      projectId: null,
      project: null,
      branch: "main",
      lastActive: new Date(Date.UTC(2026, 10, 30) - n * 60_000).toISOString(),
      subagents: 0,
      state: "sourcePresent",
      resumeBlocked: null,
      starred: false,
      tags: [],
    };
  });
}

function status(overrides: Partial<IndexStatus> = {}): IndexStatus {
  return {
    running: false,
    stores: [],
    progress: null,
    written: 0,
    revision: 0,
    marks: 0,
    paused: false,
    lastRun: null,
    problem: null,
    ...overrides,
  };
}

const counts = { mine: 13, headless: 4, everything: 17 };

describe("the library list", () => {
  it("lists my sessions by default with their title, source, folder, branch and time", async () => {
    renderList();
    await untilListed(counts.mine);
    expect(options()).toHaveLength(counts.mine);
    expect(
      screen.getByRole("radio", { name: "Mine" }).getAttribute("aria-checked"),
    ).toBe("true");

    const first = options()[0];
    expect(within(first).getByText("Rename the ranking flag")).toBeTruthy();
    expect(
      within(first).getByRole("img", { name: "Codex", hidden: true }),
    ).toBeTruthy();
    expect(first.textContent).toContain("quartz-app · main");
    expect(first.querySelector("time")?.getAttribute("dateTime")).toBe(
      "2026-11-26T12:01:53.932Z",
    );

    const main = options().find((option) =>
      option.textContent?.includes("Fix search ranking"),
    );
    expect(main?.textContent).toContain("quartz-app · main · 2 subagents");
    expect(
      within(main!).getByRole("img", { name: "Claude Code", hidden: true }),
    ).toBeTruthy();
    const codexMain = options().find((option) =>
      option.textContent?.includes("Tune search ranking"),
    );
    expect(codexMain?.textContent).toContain("1 subagent");
  });

  it("marks a session whose source was deleted, and no other", async () => {
    const library = mockData.library.map((row, at) =>
      at === 1 ? { ...row, state: "sourceDeleted" as const } : row,
    );
    renderList(createMockBackend({ library }));
    await untilListed(counts.mine);
    const marked = options().filter((option) =>
      option.textContent?.includes("Source deleted"),
    );
    expect(marked).toHaveLength(1);
    expect(marked[0].textContent).toContain(library[1].title);
  });

  it("orders rows by last activity, newest first", async () => {
    renderList();
    await untilListed(counts.mine);
    const times = options().map(
      (option) => option.querySelector("time")?.getAttribute("dateTime") ?? "",
    );
    expect(times).toEqual([...times].sort().reverse());
    expect(
      options().map((option) => option.getAttribute("aria-posinset")),
    ).toEqual(times.map((_, at) => String(at + 1)));
  });

  it("switches between Mine, Headless runs and Everything, never listing a subagent", async () => {
    const user = userEvent.setup();
    renderList();
    await untilListed(counts.mine);

    await user.click(screen.getByRole("radio", { name: "Headless runs" }));
    await untilListed(counts.headless);
    expect(options()).toHaveLength(counts.headless);

    await user.click(screen.getByRole("radio", { name: "Everything" }));
    await untilListed(counts.everything);
    expect(options()).toHaveLength(counts.everything);

    const subagents = mockData.sessions
      .filter((session) => session.kind === "subagent")
      .map((session) => session.titles.firstPrompt ?? session.id);
    expect(subagents).toHaveLength(4);
    const listed = new Set(options().map((option) => option.id));
    for (const session of mockData.sessions) {
      if (session.kind !== "subagent") continue;
      expect(listed.has(`session-${sessionKey(session)}`)).toBe(false);
    }
  });

  it("moves the filter with the arrow keys, as one Tab stop", async () => {
    const user = userEvent.setup();
    renderList();
    await untilListed(counts.mine);
    screen.getByRole("radio", { name: "Mine" }).focus();
    await user.keyboard("{ArrowRight}");
    await untilListed(counts.headless);
    expect(document.activeElement).toBe(
      screen.getByRole("radio", { name: "Headless runs" }),
    );
    expect(
      screen.getByRole("radio", { name: "Mine" }).getAttribute("tabindex"),
    ).toBe("-1");
  });

  it("mounts a bounded number of rows for 5,000 sessions, wherever it is scrolled", async () => {
    renderList(createMockBackend({ library: generated(5_000) }));
    await untilListed(5_000);
    expect(options().length).toBeLessThan(40);
    expect(titles()[0]).toBe("Generated session 0");

    const viewport = screen.getByRole("listbox", { name: "Sessions" });
    viewport.scrollTop = 56 * 3_000;
    fireEvent.scroll(viewport);
    await screen.findByText("Generated session 3000");
    expect(options().length).toBeLessThan(40);
    expect(
      screen
        .getByText("Generated session 3000")
        .closest("[role=option]")
        ?.getAttribute("aria-setsize"),
    ).toBe("5000");
  });

  it("fills as indexing adds sessions, keeping the scroll position and the selection", async () => {
    const user = userEvent.setup();
    const library = generated(30);
    const backend = renderList(
      createMockBackend({
        library,
        indexStatus: status({
          running: true,
          progress: { job: "index", done: 30, total: 200 },
          written: 30,
        }),
      }),
    );
    await untilListed(30);
    await user.click(screen.getByText("Generated session 3"));
    const viewport = screen.getByRole("listbox", { name: "Sessions" });
    viewport.scrollTop = 56 * 2;
    fireEvent.scroll(viewport);

    library.push(...generated(170, 30));
    act(() =>
      backend.emit(
        "indexStatus",
        status({
          running: true,
          progress: { job: "index", done: 200, total: 200 },
          written: 200,
        }),
      ),
    );
    await untilListed(200);
    expect(viewport.scrollTop).toBe(56 * 2);
    const selected = screen.getByRole("option", { selected: true });
    expect(selected.textContent).toContain("Generated session 3");
  });

  it("says when no store was found", async () => {
    renderList(
      createMockBackend({
        library: [],
        indexStatus: status({
          stores: mockData.indexStatus.stores.map((store) => ({
            ...store,
            state: "missing",
            sessions: 0,
          })),
          lastRun: {
            sessions: 0,
            read: 0,
            resumed: 0,
            unchanged: 0,
            failed: 0,
          },
        }),
      }),
    );
    expect(await screen.findByText("No stores found")).toBeTruthy();
    expect(
      screen.getByText(/fixtures\/claude and fixtures\/codex/),
    ).toBeTruthy();
  });

  it("offers to add a folder when no store was found", async () => {
    const user = userEvent.setup();
    const backend = renderList(
      createMockBackend({
        library: [],
        indexStatus: status({
          stores: mockData.indexStatus.stores.map((store) => ({
            ...store,
            state: "missing",
            sessions: 0,
          })),
        }),
      }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Add a folder" }),
    );
    await waitFor(async () =>
      expect(await backend.settings()).toMatchObject({
        extraFolders: [MOCK_PICKED_FOLDER],
      }),
    );
  });

  it("names the filter that matches nothing", async () => {
    const user = userEvent.setup();
    renderList(createMockBackend({ library: generated(3) }));
    await untilListed(3);
    await user.click(screen.getByRole("radio", { name: "Headless runs" }));
    expect(
      await screen.findByText("No sessions match “Headless runs”"),
    ).toBeTruthy();
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("moves the selection with the arrow keys", async () => {
    const user = userEvent.setup();
    renderList(createMockBackend({ library: generated(300) }));
    await untilListed(300);
    const listbox = screen.getByRole("listbox", { name: "Sessions" });
    listbox.focus();

    await user.keyboard("{ArrowDown}");
    const selected = () => screen.getByRole("option", { selected: true });
    expect(selected().textContent).toContain("Generated session 0");
    expect(listbox.getAttribute("aria-activedescendant")).toBe(selected().id);

    await user.keyboard("{ArrowDown}{ArrowDown}{ArrowUp}");
    expect(selected().textContent).toContain("Generated session 1");

    await user.keyboard("{End}");
    expect(await screen.findByText("Generated session 299")).toBeTruthy();
    await screen.findByRole("option", { selected: true });
    expect(selected().textContent).toContain("Generated session 299");
    expect(listbox.scrollTop).toBeGreaterThan(0);

    await user.keyboard("{Home}");
    expect(selected().textContent).toContain("Generated session 0");
    expect(listbox.scrollTop).toBe(0);
  });

  it("gives focus back to the list once a row's menu and what it opened close", async () => {
    const user = userEvent.setup();
    renderList(createMockBackend({ library: generated(3) }));
    await untilListed(3);
    const listbox = screen.getByRole("listbox", { name: "Sessions" });
    const selected = () => screen.getByRole("option", { selected: true });

    fireEvent.contextMenu(options()[1], { clientX: 40, clientY: 80 });
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(listbox);

    fireEvent.contextMenu(options()[1], { clientX: 40, clientY: 80 });
    await user.click(screen.getByRole("menuitem", { name: "Tags…" }));
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Done" }),
    );
    expect(document.activeElement).toBe(listbox);
    // The list's keys work from the row the menu was for.
    await user.keyboard("{ArrowDown}");
    expect(selected().textContent).toContain("Generated session 2");
  });
});

describe("selecting a session", () => {
  it("marks its row and hands it to the detail pane", async () => {
    const user = userEvent.setup();
    render(
      <BackendContext value={createMockBackend()}>
        <AppShell />
      </BackendContext>,
    );
    await untilListed(counts.mine);
    await user.click(screen.getByText("Fix search ranking"));
    const row = screen.getByRole("option", { selected: true });
    expect(row.textContent).toContain("Fix search ranking");
    const detail = screen.getByRole("region", { name: "Transcript" });
    expect(
      within(detail).getByRole("heading", { name: "Fix search ranking" }),
    ).toBeTruthy();
  });
});
