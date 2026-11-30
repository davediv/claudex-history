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
import { createMockBackend, type MockBackend, mockData } from "../bridge/mock";
import { formatBytes } from "../ui/bytes";
import { ArchiveSection } from "./ArchiveSection";
import { SettingsProvider } from "./SettingsProvider";

afterEach(cleanup);

/** The library with its first two sessions kept only by the archive. */
const library = mockData.library.map((row, at) =>
  at < 2 ? { ...row, state: "sourceDeleted" as const } : row,
);

function renderSection(backend: MockBackend = createMockBackend({ library })) {
  render(
    <BackendContext value={backend}>
      <SettingsProvider>
        <ArchiveSection />
      </SettingsProvider>
    </BackendContext>,
  );
  return backend;
}

function section() {
  return screen.getByRole("region", { name: "Archive" });
}

async function untilMeasured() {
  await screen.findByText(/Index 1\.3 MB/);
}

describe("the archive settings", () => {
  it("show the archive's size by source and the index's size", async () => {
    renderSection();
    await untilMeasured();
    expect(section().textContent).toContain(
      "Claude Code archive 2.4 MB · Codex archive 386 KB · Index 1.3 MB",
    );
  });

  it("ask whether to keep or purge the copies when the archive is turned off", async () => {
    const user = userEvent.setup();
    const backend = renderSection();
    await untilMeasured();
    const archive = screen.getByRole("switch", { name: "On" });
    await waitFor(() =>
      expect((archive as HTMLInputElement).disabled).toBe(false),
    );
    await user.click(archive);

    const question = screen.getByRole("group", {
      name: "Turn the archive off",
    });
    expect(question.textContent).toContain(
      "2 sessions whose source was deleted will leave the library.",
    );
    expect(document.activeElement).toBe(
      within(question).getByRole("button", { name: "Keep copies" }),
    );
    await user.click(
      within(question).getByRole("button", { name: "Keep copies" }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("group", { name: "Turn the archive off" }),
      ).toBeNull(),
    );
    await expect(backend.settings()).resolves.toMatchObject({
      archiveEnabled: false,
    });
    expect((await backend.storage()).archive).toHaveLength(2);

    // On again, with no question.
    await user.click(screen.getByRole("switch", { name: "On" }));
    await expect(backend.settings()).resolves.toMatchObject({
      archiveEnabled: true,
    });
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("purge every copy after a confirmation naming the sessions that leave", async () => {
    const user = userEvent.setup();
    const backend = renderSection();
    await untilMeasured();
    await user.click(screen.getByRole("button", { name: "Purge archive…" }));
    const confirm = screen.getByRole("group", { name: "Purge the archive" });
    expect(confirm.textContent).toContain(
      "2 sessions whose source was deleted will leave the library.",
    );
    await user.click(within(confirm).getByRole("button", { name: "Purge" }));

    expect(await screen.findByText(/Archive empty · Index/)).toBeTruthy();
    await expect(backend.settings()).resolves.toMatchObject({
      archiveEnabled: false,
    });
    const listed = await backend.sessionPage("everything", null, 0, 500);
    expect(listed.rows.some((row) => row.state === "sourceDeleted")).toBe(
      false,
    );
    expect(
      (
        screen.getByRole("button", {
          name: "Purge archive…",
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(true);
  });

  it("change nothing when a question is cancelled", async () => {
    const user = userEvent.setup();
    const backend = renderSection();
    await untilMeasured();
    await user.click(screen.getByRole("button", { name: "Purge archive…" }));
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("group")).toBeNull();
    expect((await backend.storage()).archive).toHaveLength(2);
    await expect(backend.settings()).resolves.toMatchObject({
      archiveEnabled: true,
    });
  });

  it("show how long Claude Code keeps sessions, with its advice to copy", async () => {
    // user-event stands in for the clipboard.
    const user = userEvent.setup();
    renderSection();
    const keeps = await screen.findByText(
      "Claude Code keeps sessions for 30 days",
    );
    const row = keeps.closest(".settings__row") as HTMLElement;
    expect(row.textContent).toContain("the archive keeps them");
    expect(row.textContent).toContain("raise cleanupPeriodDays");
    await user.click(
      within(row).getByRole("button", { name: "Copy setting name" }),
    );
    await expect(navigator.clipboard.readText()).resolves.toBe(
      "cleanupPeriodDays",
    );
    expect(within(row).getByRole("button", { name: "Copied" })).toBeTruthy();
  });

  it("report a purge that fails", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({ library });
    backend.fail("purgeArchive", "The archive could not be purged: busy.");
    renderSection(backend);
    await untilMeasured();
    await user.click(screen.getByRole("button", { name: "Purge archive…" }));
    await user.click(screen.getByRole("button", { name: "Purge" }));
    expect(
      await screen.findByText("The archive could not be purged: busy."),
    ).toBeTruthy();
  });
});

describe("a size", () => {
  it("reads in the unit a person expects", () => {
    expect(formatBytes(0)).toBe("0 bytes");
    expect(formatBytes(1)).toBe("1 byte");
    expect(formatBytes(999)).toBe("999 bytes");
    expect(formatBytes(1_250_000)).toBe("1.3 MB");
    expect(formatBytes(386_000)).toBe("386 KB");
    expect(formatBytes(1_400_000_000)).toBe("1.4 GB");
  });
});
