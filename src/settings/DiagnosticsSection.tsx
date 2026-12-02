import { useState } from "react";

import { useBackend } from "../bridge";
import { Button } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { useAction } from "../ui/useAction";
import { SettingRow, SettingsSection } from "./parts";

/**
 * Copy diagnostics (US-44, D-96): puts on the clipboard what the maintainer
 * needs to follow a bug report, versions and counts, with none of the
 * person's conversations, titles, projects or folders in it.
 */
export function DiagnosticsSection() {
  const backend = useBackend();
  const { busy, problem, run } = useAction();
  const [copied, setCopied] = useState(false);

  async function copy() {
    setCopied(false);
    const report = await backend.diagnostics();
    try {
      await navigator.clipboard.writeText(report);
    } catch {
      throw new Error("The clipboard could not be written to. Try again.");
    }
  }

  return (
    <SettingsSection title="Diagnostics">
      <SettingRow
        label="Copy diagnostics"
        description="For a bug report: the versions of the app, macOS and Claude Code or Codex, and counts of stores, sessions and records it could not read. None of your conversations, titles, projects or folders."
      >
        {/* Never disabled while copying, so the focus stays on it. */}
        <Button
          onClick={() => {
            if (!busy) void run(copy(), () => setCopied(true));
          }}
        >
          {busy ? "Copying…" : "Copy diagnostics"}
        </Button>
      </SettingRow>
      {copied && (
        <NoticeBanner tone="success">
          Diagnostics copied. Paste them into your bug report.
        </NoticeBanner>
      )}
      {problem && (
        <NoticeBanner tone="error" title="Diagnostics could not be copied">
          {problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}
