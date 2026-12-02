import js from "@eslint/js";
import { defineConfig, globalIgnores } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";
import reactRefresh from "eslint-plugin-react-refresh";
import globals from "globals";
import tseslint from "typescript-eslint";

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
