import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { BackendContext } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import { createMockBackend, type MockBackend, mockData } from "../bridge/mock";
import { IndexProgress, QUIET_RUN_MS } from "./IndexProgress";

afterEach(cleanup);

const stores = mockData.indexStatus.stores;

const running: IndexStatus = {
  running: true,
  stores,
  progress: { job: "index", done: 3, total: 21 },
  written: 3,
  paused: false,
  lastRun: null,
  problem: null,
  revision: 0,
  marks: 0,
};

const upToDate: IndexStatus = {
  running: false,
  stores,
  progress: { job: "index", done: 21, total: 21 },
  written: 0,
  paused: false,
  lastRun: { sessions: 21, read: 0, resumed: 0, unchanged: 21, failed: 0 },
  problem: null,
  revision: 0,
  marks: 0,
};

function renderProgress(backend: MockBackend) {
  return render(
    <BackendContext value={backend}>
      <IndexProgress />
    </BackendContext>,
  );
}

describe("the index progress", () => {
  it("shows what the finished fixture run indexed", async () => {
    renderProgress(createMockBackend());
    expect((await screen.findByRole("status")).textContent).toBe(
      "Indexed 21 sessions",
    );
  });

  it("follows a run from its progress to up to date", async () => {
    const backend = createMockBackend({ indexStatus: running });
    renderProgress(backend);
    const bar = await screen.findByRole("progressbar", {
      name: "Indexing sessions… 3 of 21",
    });
    expect(bar.getAttribute("aria-valuenow")).toBe("14");

    act(() => backend.emit("indexStatus", upToDate));
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("status").textContent).toBe(
      "Up to date · 21 sessions",
    );
  });

  it("says it is finding sessions before the stores are listed", async () => {
    renderProgress(
      createMockBackend({
        indexStatus: { ...running, stores: [], progress: null },
      }),
    );
    const bar = await screen.findByRole("progressbar", {
      name: "Finding sessions…",
    });
    expect(bar.getAttribute("aria-valuenow")).toBeNull();
  });

  it("counts the session files that could not be read", async () => {
    renderProgress(
      createMockBackend({
        indexStatus: {
          ...upToDate,
          lastRun: {
            sessions: 21,
            read: 20,
            resumed: 0,
            unchanged: 0,
            failed: 1,
          },
        },
      }),
    );
    expect((await screen.findByRole("status")).textContent).toBe(
      "Indexed 21 sessions · 1 could not be read",
    );
  });

  it("names a store that is missing in the line that ends a run", async () => {
    const [claude, codex] = stores;
    renderProgress(
      createMockBackend({
        indexStatus: {
          ...upToDate,
          stores: [claude, { ...codex, state: "missing", sessions: 0 }],
        },
      }),
    );
    expect((await screen.findByRole("status")).textContent).toBe(
      "Up to date · 21 sessions · Codex not found",
    );
  });

  it("shows a pause, and resumes it", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({ settings: { indexingPaused: true } });
    renderProgress(backend);
    expect((await screen.findByRole("status")).textContent).toBe(
      "Indexing paused",
    );
    await user.click(screen.getByRole("button", { name: "Resume" }));
    expect((await screen.findByRole("status")).textContent).toBe(
      "Indexed 21 sessions",
    );
    await expect(backend.settings()).resolves.toMatchObject({
      indexingPaused: false,
    });
  });

  it("does not flash the quick runs that keep the library current", async () => {
    const backend = createMockBackend({ indexStatus: upToDate });
    renderProgress(backend);
    await screen.findByRole("status");
    act(() =>
      backend.emit("indexStatus", {
        ...upToDate,
        running: true,
        progress: { job: "index", done: 0, total: 21 },
      }),
    );
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("status").textContent).toBe(
      "Up to date · 21 sessions",
    );
    expect(
      await screen.findByRole("progressbar", {}, { timeout: QUIET_RUN_MS * 3 }),
    ).toBeTruthy();
  });

  it("shows why a run stopped", async () => {
    renderProgress(
      createMockBackend({
        indexStatus: { ...upToDate, problem: "The library database failed." },
      }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "The library database failed.",
    );
  });
});
