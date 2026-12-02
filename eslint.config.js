import js from "@eslint/js";
import { defineConfig, globalIgnores } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";
import reactRefresh from "eslint-plugin-react-refresh";
import globals from "globals";
import tseslint from "typescript-eslint";

/**
 * What the rules that forbid a request from the interface say. The release
 * gate (scripts/gate/network.ts) finds their findings by it.
 */
export const NO_REQUEST =
  "The interface makes no network request (NFR-07); the update check is the core's.";

export default defineConfig([
  globalIgnores([
    "dist",
    "src-tauri",
    "src/bridge/generated",
    // The corpus fixtures/build.ts writes; the generator itself is linted.
    "fixtures/claude",
    "fixtures/codex",
    "fixtures/expected.json",
  ]),
  {
    files: ["**/*.{ts,tsx}"],
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      reactRefresh.configs.vite,
    ],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.browser,
    },
  },
  {
    // The interface reaches the core only through the bridge client (D-92).
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["src/bridge/tauri.ts", "src/bridge/**/*.test.{ts,tsx}"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            {
              group: ["@tauri-apps/*"],
              message:
                "Call the core through the bridge client (src/bridge), not the Tauri API.",
            },
          ],
        },
      ],
    },
  },
  {
    // The interface makes no network request (NFR-07): the update check, the
    // only request the app makes, is the core's.
    files: ["src/**/*.{ts,tsx}"],
    rules: {
      "no-restricted-globals": [
        "error",
        ...[
          "fetch",
          "XMLHttpRequest",
          "WebSocket",
          "EventSource",
          "WebTransport",
        ].map((name) => ({ name, message: NO_REQUEST })),
      ],
      "no-restricted-properties": [
        "error",
        ...["window", "globalThis", "self"].map((object) => ({
          object,
          property: "fetch",
          message: NO_REQUEST,
        })),
        { object: "navigator", property: "sendBeacon", message: NO_REQUEST },
      ],
    },
  },
  {
    files: [
      "scripts/**/*.ts",
      "vite.config.ts",
      "fixtures/*.ts",
      "playwright.config.ts",
      "e2e/**/*.ts",
    ],
    languageOptions: { globals: globals.node },
  },
]);
