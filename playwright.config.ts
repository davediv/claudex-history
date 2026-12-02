// The four interface journeys (D-68): Chromium drives the interface in a
// plain browser against the mock backend (`bun run dev:mock`), whose data is
// the fixture corpus's snapshot (D-98). `bun run e2e` runs them.
import { defineConfig, devices } from "@playwright/test";

/** Where `bun run dev:mock` serves the interface; Vite's port is fixed. */
const URL = "http://localhost:1420";

export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  // Never more than two browsers at once, so a run cannot take every core.
  workers: 2,
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: {
    baseURL: URL,
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
  webServer: {
    command: "bun run dev:mock",
    url: URL,
    reuseExistingServer: true,
    timeout: 60_000,
  },
});
