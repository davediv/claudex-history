import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { BackendContext } from "../bridge";
import { createMockBackend, type MockBackend, mockData } from "../bridge/mock";
import { DiagnosticsSection } from "./DiagnosticsSection";

afterEach(cleanup);

function renderSection(backend: MockBackend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <DiagnosticsSection />
    </BackendContext>,
  );
  return backend;
}

/** Every title, folder and branch the mock library and its sessions name. */
function privateNames(): string[] {
  const names = new Set<string>();
  for (const row of mockData.library) {
    for (const value of [row.title, row.branch, row.folder]) {
      if (value) names.add(value);
    }
  }
  for (const project of mockData.projects) {
    names.add(project.name);
    names.add(project.root);
  }
  for (const session of mockData.sessions) {
    for (const folder of session.folders) names.add(folder);
    for (const title of Object.values(session.titles)) {
      if (title) names.add(title);
    }
  }
  for (const store of mockData.indexStatus.stores) names.add(store.path);
  return [...names].filter((name) => name.length > 3);
}

describe("copy diagnostics", () => {
  it("copies versions and counts, and says so", async () => {
    // user-event stands in for the clipboard.
    const user = userEvent.setup();
    renderSection();
    await user.click(screen.getByRole("button", { name: "Copy diagnostics" }));
    expect(
      await screen.findByText(
        "Diagnostics copied. Paste them into your bug report.",
      ),
    ).toBeTruthy();
    const copied = await navigator.clipboard.readText();
    for (const line of [
      "App version: 0.1.0-mock",
      "macOS: ",
      "Architecture: ",
      "Stores: 2",
      "Sessions: 21",
      "- Claude Code: 11 (1 headless, 8 mine, 2 subagent)",
      "- Claude Code 2.1.332: 9 sessions; 1 unrecognised record; 1 malformed line",
      "- Codex 0.172.0: 8 sessions; 1 unrecognised record; 1 malformed line",
      "Index: ",
      "Archive: ",
    ]) {
      expect(copied).toContain(line);
    }
  });

  it("holds no title, project, folder or branch", async () => {
    const user = userEvent.setup();
    renderSection();
    await user.click(screen.getByRole("button", { name: "Copy diagnostics" }));
    await screen.findByText(/Diagnostics copied/);
    const copied = await navigator.clipboard.readText();
    const names = privateNames();
    expect(names.length).toBeGreaterThan(20);
    for (const name of names) expect(copied).not.toContain(name);
  });

  it("says when the diagnostics could not be gathered", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    backend.fail("diagnostics", "The library database failed.");
    renderSection(backend);
    await user.click(screen.getByRole("button", { name: "Copy diagnostics" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "The library database failed.",
    );
    expect(screen.queryByText(/Diagnostics copied/)).toBeNull();
  });
});
