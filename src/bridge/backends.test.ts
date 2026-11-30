import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";

import { BridgeError } from "./error";
import type { Progress } from "./generated/Progress";
import { createMockBackend, mockData } from "./mock";
import { createTauriBackend } from "./tauri";

const progress: Progress = { job: "index", done: 3, total: 10 };

describe("the Tauri backend", () => {
  afterEach(() => clearMocks());

  it("calls the core's command and returns its result", async () => {
    const info = { version: "0.1.0", dataDir: "/data" };
    mockIPC((command) => (command === "app_info" ? info : undefined));
    await expect(createTauriBackend().appInfo()).resolves.toEqual(info);
  });

  it("asks the core for a page of the library by filter and range", async () => {
    const page = { offset: 100, rows: [], total: 120 };
    let asked: unknown;
    mockIPC((command, args) => {
      asked = { command, args };
      return page;
    });
    await expect(
      createTauriBackend().sessionPage("headless", 7, 100, 50),
    ).resolves.toEqual(page);
    expect(asked).toEqual({
      command: "session_page",
      args: { filter: "headless", project: 7, offset: 100, limit: 50 },
    });
  });

  it("sends only the settings that change, and returns every setting", async () => {
    let asked: unknown;
    mockIPC((command, args) => {
      asked = { command, args };
      return { theme: "light" };
    });
    await expect(
      createTauriBackend().updateSettings({ theme: "light" }),
    ).resolves.toEqual({ theme: "light" });
    expect(asked).toEqual({
      command: "update_settings",
      args: { changes: { theme: "light" } },
    });
  });

  it("turns a failing command into a typed error with the core's message", async () => {
    mockIPC(() => {
      throw { message: "The data folder is not readable." };
    });
    const failure = createTauriBackend().appInfo();
    await expect(failure).rejects.toBeInstanceOf(BridgeError);
    await expect(failure).rejects.toMatchObject({
      command: "app_info",
      message: "The data folder is not readable.",
    });
  });

  it("delivers the core's progress events until unlistened", async () => {
    mockIPC(() => undefined, { shouldMockEvents: true });
    const handler = vi.fn();
    const unlisten = await createTauriBackend().listen("progress", handler);
    await emit("progress", progress);
    expect(handler).toHaveBeenCalledWith(progress);
    unlisten();
    await emit("progress", progress);
    expect(handler).toHaveBeenCalledTimes(1);
  });
});

describe("the mock backend", () => {
  it("serves the same contract from memory", async () => {
    await expect(createMockBackend().appInfo()).resolves.toMatchObject({
      version: expect.any(String),
      dataDir: expect.any(String),
    });
  });

  it("fails a command with a typed error on request", async () => {
    const mock = createMockBackend();
    mock.fail("appInfo", "Mock failure.");
    await expect(mock.appInfo()).rejects.toEqual(
      new BridgeError("app_info", "Mock failure."),
    );
  });

  it("delivers emitted progress events until unlistened", async () => {
    const mock = createMockBackend();
    const handler = vi.fn();
    const unlisten = await mock.listen("progress", handler);
    mock.emit("progress", progress);
    expect(handler).toHaveBeenCalledWith(progress);
    unlisten();
    mock.emit("progress", progress);
    expect(handler).toHaveBeenCalledTimes(1);
  });

  it("serves the fixture corpus as the core indexes it", async () => {
    const status = await createMockBackend().indexStatus();
    expect(status.running).toBe(false);
    expect(status.stores.map((store) => [store.name, store.sessions])).toEqual([
      ["Claude Code", 11],
      ["Codex", 10],
    ]);
    expect(status.lastRun?.sessions).toBe(21);
    expect(mockData.sessions).toHaveLength(21);
    expect(mockData.library).toHaveLength(17);
    expect(mockData.projects.map((project) => project.name)).toEqual([
      "quartz-app",
      "scratch-notes",
      "/tmp/claudex-fixtures/gone-project",
      "harbor-cli",
    ]);
    expect(Object.keys(mockData.transcripts)).toHaveLength(21);
  });
});

describe("BridgeError", () => {
  it("reads the message from whatever a call rejected with", () => {
    expect(BridgeError.from("c", { message: "object" }).message).toBe("object");
    expect(BridgeError.from("c", "string").message).toBe("string");
    expect(BridgeError.from("c", 42).message).toBe("42");
    const error = new BridgeError("c", "kept");
    expect(BridgeError.from("other", error)).toBe(error);
  });
});
