import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { BackendContext } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import { createMockBackend, type MockBackend, mockData } from "../bridge/mock";
import { IndexProgress } from "./IndexProgress";

afterEach(cleanup);

const stores = mockData.indexStatus.stores;

const running: IndexStatus = {
  running: true,
  stores,
  progress: { job: "index", done: 3, total: 21 },
  lastRun: null,
  problem: null,
};

const upToDate: IndexStatus = {
  running: false,
  stores,
  progress: { job: "index", done: 21, total: 21 },
  lastRun: { sessions: 21, read: 0, resumed: 0, unchanged: 21, failed: 0 },
  problem: null,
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

describe("the mock's index status", () => {
  it("is the fixture corpus as the core indexes it", async () => {
    const status = await createMockBackend().indexStatus();
    expect(status.running).toBe(false);
    expect(status.stores.map((store) => [store.name, store.sessions])).toEqual([
      ["Claude Code", 11],
      ["Codex", 10],
    ]);
    expect(status.lastRun?.sessions).toBe(21);
    expect(mockData.sessions).toHaveLength(21);
    expect(Object.keys(mockData.transcripts)).toHaveLength(21);
  });
});
