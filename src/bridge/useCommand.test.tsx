import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { type Backend, BackendContext, useCommand } from "./index";
import { createMockBackend, mockData } from "./mock";

const appInfo = (backend: Backend) => backend.appInfo();

function Version() {
  const state = useCommand(appInfo);
  switch (state.status) {
    case "loading":
      return <p>Loading…</p>;
    case "ready":
      return <p>Version {state.data.version}</p>;
    case "failed":
      return <p role="alert">{state.error.message}</p>;
  }
}

describe("a component calling the core", () => {
  afterEach(cleanup);

  it("shows the result", async () => {
    render(
      <BackendContext value={createMockBackend()}>
        <Version />
      </BackendContext>,
    );
    expect(
      await screen.findByText(`Version ${mockData.appVersion}`),
    ).toBeTruthy();
  });

  it("shows the error state with the core's message when the command fails", async () => {
    const mock = createMockBackend();
    mock.fail("appInfo", "The data folder is not readable.");
    render(
      <BackendContext value={mock}>
        <Version />
      </BackendContext>,
    );
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("The data folder is not readable.");
  });
});
