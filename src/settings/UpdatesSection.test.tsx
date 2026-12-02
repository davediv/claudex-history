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
import type { UpdateOffer } from "../bridge/generated/UpdateOffer";
import { createMockBackend, type MockBackend } from "../bridge/mock";
import { SettingsProvider } from "./SettingsProvider";
import { UpdatesSection } from "./UpdatesSection";

afterEach(cleanup);

const NEWER: UpdateOffer = {
  version: "9.9.9",
  currentVersion: "0.1.0-mock",
  notes: "Faster search.",
};

function renderSection(backend: MockBackend = createMockBackend()) {
  render(
    <BackendContext value={backend}>
      <SettingsProvider>
        <UpdatesSection />
      </SettingsProvider>
    </BackendContext>,
  );
  return backend;
}

function section() {
  return screen.getByRole("region", { name: "Updates" });
}

/** The check's switch, once the settings it shows have arrived. */
async function checkSwitch(): Promise<HTMLInputElement> {
  const check = screen.getByRole<HTMLInputElement>("switch", {
    name: "Automatically",
  });
  await waitFor(() => expect(check.disabled).toBe(false));
  return check;
}

describe("the updates settings", () => {
  it("have the check on for a fresh install and show the version running", async () => {
    renderSection();
    expect((await checkSwitch()).checked).toBe(true);
    expect(
      await within(section()).findByText("Claudex History 0.1.0-mock"),
    ).toBeTruthy();
    expect(section().textContent).toContain(
      "It is the only network request the app makes",
    );
  });

  it("turn the check off, and it stays off", async () => {
    const user = userEvent.setup();
    const backend = renderSection();
    await user.click(await checkSwitch());
    await waitFor(async () =>
      expect(await backend.settings()).toMatchObject({ updateCheck: false }),
    );
    expect((await checkSwitch()).checked).toBe(false);
  });

  it("say this is the newest version when Check now finds none", async () => {
    const user = userEvent.setup();
    renderSection();
    await user.click(screen.getByRole("button", { name: "Check now" }));
    expect(
      await within(section()).findByText("This is the newest version."),
    ).toBeTruthy();
  });

  it("look at once with Check now, even with the check off, and say what they found", async () => {
    const user = userEvent.setup();
    const backend = renderSection(
      createMockBackend({ update: NEWER, settings: { updateCheck: false } }),
    );
    await expect(backend.updateOffer()).resolves.toBeNull();
    await user.click(screen.getByRole("button", { name: "Check now" }));
    expect(
      await within(section()).findByText("Version 9.9.9 is available."),
    ).toBeTruthy();
    await expect(backend.updateOffer()).resolves.toEqual(NEWER);
  });

  it("report a check started with Check now that failed", async () => {
    const user = userEvent.setup();
    const backend = createMockBackend();
    backend.fail(
      "checkForUpdate",
      "The release feed could not be read: the network is offline.",
    );
    renderSection(backend);
    await user.click(screen.getByRole("button", { name: "Check now" }));
    const alert = await within(section()).findByRole("alert");
    expect(alert.textContent).toContain("Could not check for updates");
    expect(alert.textContent).toContain("the network is offline");
    expect(
      screen.getByRole<HTMLButtonElement>("button", { name: "Check now" })
        .disabled,
    ).toBe(false);
  });
});
