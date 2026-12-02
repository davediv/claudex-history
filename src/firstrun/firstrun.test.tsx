import {
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { IndexStatus } from "../bridge/generated/IndexStatus";
import type { StoreReport } from "../bridge/generated/StoreReport";
import {
  createMockBackend,
  MOCK_PICKED_FOLDER,
  mockData,
  type MockOptions,
} from "../bridge/mock";
import { withFirstRun } from "../bridge/mock-firstrun";
import { renderShell, untilListed } from "../test/shell";

afterEach(cleanup);

const [CLAUDE, CODEX] = mockData.indexStatus.stores as [
  StoreReport,
  StoreReport,
];
const missing = (store: StoreReport): StoreReport => ({
  ...store,
  state: "missing",
  sessions: 0,
});

/** The library's newest session, which the list shows first. */
const NEWEST = mockData.library[0]?.title ?? "";

/** A fresh install's index status: its first run under way, these stores found. */
function indexing(stores: StoreReport[]): IndexStatus {
  return {
    ...mockData.indexStatus,
    stores,
    running: true,
    progress: { job: "index", done: 7, total: 21 },
    lastRun: null,
  };
}

/** The main window on a fresh install, with `options` besides. */
function freshInstall(options: MockOptions = {}) {
  return renderShell(
    createMockBackend({
      indexStatus: indexing([CLAUDE, CODEX]),
      ...options,
      settings: { firstRunDone: false, ...options.settings },
    }),
  );
}

const flow = () => screen.queryByRole("dialog", { name: /./ });
const step = (name: string) => screen.findByRole("dialog", { name });
const press = (name: string) =>
  userEvent.click(screen.getByRole("button", { name }));

/** Goes from the first step to the last. */
async function toLastStep() {
  await step("Welcome to Claudex History");
  await press("Continue");
  await step("What it keeps");
  await press("Continue");
  return step("How you open it");
}

/** Tabs forward until the focus is on `name`, as a keyboard would. */
async function tabTo(name: string) {
  for (let stops = 0; stops < 20; stops += 1) {
    const focused = document.activeElement;
    const named =
      focused instanceof HTMLElement &&
      (focused.getAttribute("aria-label") ??
        focused.closest("label")?.textContent ??
        focused.textContent);
    if (named === name) return;
    await userEvent.tab();
  }
  throw new Error(`Tab never reached ${name}`);
}

describe("the first run", () => {
  it("appears on a fresh install and never again once finished", async () => {
    const backend = freshInstall();
    await toLastStep();
    await press("Open the library");
    await waitFor(() => expect(flow()).toBeNull());
    expect((await backend.settings()).firstRunDone).toBe(true);

    cleanup();
    renderShell(backend);
    await untilListed(NEWEST);
    expect(flow()).toBeNull();
  });

  it("reports each source found with its sessions, and one missing as normal", async () => {
    freshInstall({ indexStatus: indexing([CLAUDE, missing(CODEX)]) });
    const found = within(
      await screen.findByRole("list", { name: "What it found" }),
    );
    const [claude, codex] = found.getAllByRole("listitem");
    expect(claude?.textContent).toContain(
      `Claude Code: ${CLAUDE.sessions} sessions`,
    );
    expect(codex?.textContent).toContain(
      "Codex: not found, which is fine if you don't use it.",
    );
    expect(screen.queryByRole("button", { name: "Add a folder…" })).toBeNull();
  });

  it("offers a folder picker that adds an extra folder when neither is found", async () => {
    const backend = freshInstall({
      indexStatus: indexing([missing(CLAUDE), missing(CODEX)]),
      library: [],
      projects: [],
    });
    await step("Welcome to Claudex History");
    expect(
      screen.getByText(/Neither was found in its usual folder/),
    ).toBeTruthy();
    await press("Add a folder…");
    await waitFor(() =>
      expect(
        screen.getByRole("list", { name: "What it found" }).textContent,
      ).toContain(`Codex in ${MOCK_PICKED_FOLDER}: 3 sessions`),
    );
    expect((await backend.settings()).extraFolders).toEqual([
      MOCK_PICKED_FOLDER,
    ]);
    // Another can be added, and the focus stays on the button.
    const another = screen.getByRole("button", { name: "Add another folder…" });
    expect(document.activeElement).toBe(another);
  });

  it("states that the archive is on and that the update check is its only network request, each with a switch", async () => {
    const backend = freshInstall();
    await step("Welcome to Claudex History");
    await press("Continue");
    const keeps = within(await step("What it keeps"));
    expect(keeps.getByText("The archive is on")).toBeTruthy();
    expect(
      keeps.getByText(/keeps a compressed copy of every session/),
    ).toBeTruthy();
    expect(
      keeps.getByText("The update check is its only network request"),
    ).toBeTruthy();
    const archive = keeps.getByRole("switch", { name: "Archive sessions" });
    const updates = keeps.getByRole("switch", { name: "Check for updates" });
    expect(archive).toHaveProperty("checked", true);
    expect(updates).toHaveProperty("checked", true);

    await userEvent.click(updates);
    await waitFor(() => expect(updates).toHaveProperty("checked", false));
    expect((await backend.settings()).updateCheck).toBe(false);
    expect((await backend.settings()).archiveEnabled).toBe(true);
  });

  it("offers launch at login, off unless chosen, and a hotkey to change or skip", async () => {
    const backend = freshInstall();
    const opens = within(await toLastStep());
    const login = opens.getByRole("switch", { name: "Open at login" });
    expect(login).toHaveProperty("checked", false);
    const current = () => opens.getByLabelText("Current hotkey").textContent;
    expect(current()).toBe("⌥⇧Space");

    await press("Change…");
    fireEvent.keyDown(
      opens.getByRole("button", { name: "Press a shortcut…" }),
      {
        key: "k",
        code: "KeyK",
        ctrlKey: true,
        altKey: true,
      },
    );
    await waitFor(() => expect(current()).toBe("⌃⌥K"));
    await press("Skip");
    await waitFor(() => expect(current()).toBe("None"));

    await userEvent.click(login);
    await waitFor(() => expect(login).toHaveProperty("checked", true));
    const stored = await backend.settings();
    expect(stored.launchAtLogin).toBe(true);
    expect(stored.quickSearchHotkey).toBeNull();
  });

  it("reports a hotkey that cannot be registered, as proposed or as chosen", async () => {
    const backend = freshInstall({
      hotkeyProblem:
        "Alt+Shift+Space could not be registered: another app may be using it.",
    });
    const opens = within(await toLastStep());
    expect(
      await opens.findByText(/^Alt\+Shift\+Space could not be registered/),
    ).toBeTruthy();
    expect(opens.getByText("The hotkey is not working")).toBeTruthy();

    backend.fail(
      "updateSettings",
      "That shortcut could not be registered: another app may be using it. The previous one is kept.",
    );
    await press("Change…");
    fireEvent.keyDown(
      opens.getByRole("button", { name: "Press a shortcut…" }),
      {
        key: "j",
        code: "KeyJ",
        metaKey: true,
        altKey: true,
      },
    );
    expect((await opens.findByRole("alert")).textContent).toContain(
      "The previous one is kept.",
    );
    expect(opens.getByLabelText("Current hotkey").textContent).toBe("⌥⇧Space");
  });

  it("opens over indexing already under way, and finishing shows the library listing sessions", async () => {
    freshInstall();
    await step("Welcome to Claudex History");
    expect(
      screen.getByRole("progressbar", {
        name: "Indexing in the background: 7 of 21 sessions",
      }),
    ).toBeTruthy();
    await toLastStep();
    await press("Open the library");
    await untilListed(NEWEST);
    expect(flow()).toBeNull();
  });

  it("can be completed with the keyboard alone, Esc going back a step", async () => {
    const user = userEvent.setup();
    const backend = freshInstall();
    const first = await step("Welcome to Claudex History");
    expect(document.activeElement?.textContent).toBe(
      "Welcome to Claudex History",
    );
    expect(first.contains(document.activeElement)).toBe(true);

    await tabTo("Continue");
    await user.keyboard("{Enter}");
    await step("What it keeps");
    await tabTo("Check for updates");
    await user.keyboard(" ");
    await waitFor(async () =>
      expect((await backend.settings()).updateCheck).toBe(false),
    );
    await user.keyboard("{Escape}");
    await step("Welcome to Claudex History");
    await tabTo("Continue");
    await user.keyboard("{Enter}");
    await step("What it keeps");
    await tabTo("Continue");
    await user.keyboard("{Enter}");

    await step("How you open it");
    await tabTo("Change…");
    await user.keyboard("{Enter}");
    await user.keyboard("{Control>}{Alt>}k{/Alt}{/Control}");
    await waitFor(async () =>
      expect((await backend.settings()).quickSearchHotkey).toBe(
        "Control+Alt+KeyK",
      ),
    );
    await tabTo("Open the library");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(flow()).toBeNull());
    expect((await backend.settings()).firstRunDone).toBe(true);
  });

  it("holds back the update prompt until it is finished", async () => {
    freshInstall({
      update: { version: "9.9.9", currentVersion: "0.1.0", notes: null },
    });
    await toLastStep();
    expect(
      screen.queryByRole("dialog", {
        name: "Claudex History 9.9.9 is available",
      }),
    ).toBeNull();
    await press("Open the library");
    expect(
      await screen.findByRole("dialog", {
        name: "Claudex History 9.9.9 is available",
      }),
    ).toBeTruthy();
  });
});

describe("the mock build's first run", () => {
  it("finds both stores, one, or neither as the address asks", () => {
    const found = (variant: string) =>
      withFirstRun(mockData, `?firstrun=${variant}`).indexStatus?.stores.map(
        (store) => `${store.source}:${store.state}`,
      );
    expect(found("both")).toEqual(["claudeCode:found", "codex:found"]);
    expect(found("one")).toEqual(["claudeCode:found", "codex:missing"]);
    expect(found("none")).toEqual(["claudeCode:missing", "codex:missing"]);
    const one = withFirstRun(mockData, "?firstrun=one");
    expect(one.settings).toEqual({ firstRunDone: false });
    expect(one.library?.every((row) => row.source === "claudeCode")).toBe(true);
    expect(withFirstRun(mockData, "?generated=10")).toEqual({});
  });
});
