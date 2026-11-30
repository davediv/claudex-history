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
import {
  createMockBackend,
  MOCK_PICKED_FOLDER,
  type MockBackend,
} from "../bridge/mock";
import { FoldersSection } from "./FoldersSection";
import { SettingsProvider } from "./SettingsProvider";

afterEach(cleanup);

function renderSection(backend: MockBackend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <SettingsProvider>
        <FoldersSection />
      </SettingsProvider>
    </BackendContext>,
  );
  return backend;
}

describe("the folder settings", () => {
  it("list each store found with its source, folder, state and sessions", async () => {
    renderSection();
    const stores = await screen.findByRole("list", { name: "Stores found" });
    const lines = within(stores).getAllByRole("listitem");
    expect(lines).toHaveLength(2);
    expect(
      within(lines[0]).getByRole("img", { name: "Claude Code" }),
    ).toBeTruthy();
    expect(lines[0].textContent).toContain("11 sessions");
    expect(within(lines[1]).getByRole("img", { name: "Codex" })).toBeTruthy();
    expect(lines[1].textContent).toContain("10 sessions");
  });

  it("add a picked folder, labelled with its source, and remove it", async () => {
    const user = userEvent.setup();
    const backend = renderSection();
    await user.click(
      await screen.findByRole("button", { name: "Add folder…" }),
    );

    const added = await screen.findByRole("list", { name: "Extra folders" });
    const line = within(added).getByRole("listitem");
    expect(line.textContent).toContain(MOCK_PICKED_FOLDER);
    expect(within(line).getByRole("img", { name: "Codex" })).toBeTruthy();
    await waitFor(() => expect(line.textContent).toContain("3 sessions"));
    await expect(backend.settings()).resolves.toMatchObject({
      extraFolders: [MOCK_PICKED_FOLDER],
    });

    await user.click(
      within(line).getByRole("button", {
        name: `Remove ${MOCK_PICKED_FOLDER}`,
      }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("list", { name: "Extra folders" })).toBeNull(),
    );
    await expect(backend.settings()).resolves.toMatchObject({
      extraFolders: [],
    });
  });

  it("report a folder with no sessions it recognises, which can be removed", async () => {
    const user = userEvent.setup();
    renderSection(createMockBackend({ pickedFolder: "/Users/you/notes" }));
    await user.click(
      await screen.findByRole("button", { name: "Add folder…" }),
    );
    const line = within(
      await screen.findByRole("list", { name: "Extra folders" }),
    ).getByRole("listitem");
    expect(line.textContent).toContain(
      "No Claude Code or Codex sessions found here",
    );
    expect(within(line).queryByRole("img")).toBeNull();
    await user.click(within(line).getByRole("button", { name: /Remove/ }));
    await waitFor(() =>
      expect(screen.queryByRole("list", { name: "Extra folders" })).toBeNull(),
    );
  });

  it("add nothing when the picker is cancelled", async () => {
    const user = userEvent.setup();
    const backend = renderSection(createMockBackend({ pickedFolder: null }));
    await user.click(
      await screen.findByRole("button", { name: "Add folder…" }),
    );
    await expect(backend.extraFolders()).resolves.toEqual([]);
    expect(screen.queryByRole("list", { name: "Extra folders" })).toBeNull();
  });

  it("say why a folder could not be added", async () => {
    const user = userEvent.setup();
    renderSection(
      createMockBackend({ settings: { extraFolders: [MOCK_PICKED_FOLDER] } }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Add folder…" }),
    );
    expect(
      await screen.findByText(`${MOCK_PICKED_FOLDER} is already in the list.`),
    ).toBeTruthy();
  });
});
