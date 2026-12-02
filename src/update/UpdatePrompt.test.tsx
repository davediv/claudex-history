import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { UpdateOffer } from "../bridge/generated/UpdateOffer";
import { createMockBackend } from "../bridge/mock";
import { renderShell } from "../test/shell";

afterEach(cleanup);

const NEWER: UpdateOffer = {
  version: "9.9.9",
  currentVersion: "0.1.0",
  notes: "Faster search.\nA new stats view.",
};

const TITLE = "Claudex History 9.9.9 is available";

function prompt(): Promise<HTMLElement> {
  return screen.findByRole("dialog", { name: TITLE });
}

function noPrompt() {
  expect(screen.queryByRole("dialog", { name: TITLE })).toBeNull();
}

/** Lets every answer already asked for arrive. */
function settle() {
  return act(() => new Promise((resolve) => setTimeout(resolve, 20)));
}

describe("the update prompt", () => {
  it("offers the newer version the launch check found, with its notes", async () => {
    renderShell(createMockBackend({ update: NEWER }));
    const dialog = await prompt();
    expect(dialog.textContent).toContain("You have version 0.1.0.");
    expect(
      within(dialog).getByRole("region", { name: "Release notes" }).textContent,
    ).toBe(NEWER.notes);
    expect(document.activeElement).toBe(
      within(dialog).getByRole("button", { name: "Install" }),
    );
  });

  it("is put off with Later until the next check, which offers it again", async () => {
    const user = userEvent.setup();
    const backend = renderShell(createMockBackend({ update: NEWER }));
    await user.click(
      within(await prompt()).getByRole("button", { name: "Later" }),
    );
    await waitFor(noPrompt);
    await expect(backend.updateOffer()).resolves.toBeNull();

    await act(() => backend.checkForUpdate());
    expect(await prompt()).toBeTruthy();
  });

  it("shows nothing with the check off, or with no newer version", async () => {
    renderShell(
      createMockBackend({ update: NEWER, settings: { updateCheck: false } }),
    );
    await settle();
    noPrompt();
    cleanup();

    renderShell(createMockBackend());
    await settle();
    noPrompt();
  });

  it("opens over settings when Check now finds a newer version, and Esc puts it off", async () => {
    const user = userEvent.setup();
    renderShell(
      createMockBackend({ update: NEWER, settings: { updateCheck: false } }),
    );
    await user.keyboard("{Meta>},{/Meta}");
    const settings = await screen.findByRole("dialog", { name: "Settings" });
    await user.click(
      within(settings).getByRole("button", { name: "Check now" }),
    );
    await prompt();
    await user.keyboard("{Escape}");
    await waitFor(noPrompt);
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  });

  it("installs when asked, then waits for the relaunch", async () => {
    const user = userEvent.setup();
    renderShell(createMockBackend({ update: NEWER }));
    const dialog = await prompt();
    await user.click(within(dialog).getByRole("button", { name: "Install" }));
    expect(
      await within(dialog).findByText(
        "Installed. Claudex History is relaunching.",
      ),
    ).toBeTruthy();
    // Busy, it stays enabled so the focus stays in the dialog.
    expect(
      within(dialog)
        .getByRole("button", { name: "Later" })
        .getAttribute("aria-disabled"),
    ).toBe("true");
  });

  it("reports a download that was refused, and can still be put off", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend({ update: NEWER });
    backend.fail(
      "installUpdate",
      "The download was refused: its signature does not verify against the app's updater key. Nothing was installed.",
    );
    renderShell(backend);
    const dialog = await prompt();
    await user.click(within(dialog).getByRole("button", { name: "Install" }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert.textContent).toContain("The update was not installed");
    expect(alert.textContent).toContain("The download was refused");

    await user.click(within(dialog).getByRole("button", { name: "Later" }));
    await waitFor(noPrompt);
  });
});
