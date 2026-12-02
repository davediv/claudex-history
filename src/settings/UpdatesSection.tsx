import { useState } from "react";

import { type Backend, useBackend, useCommand } from "../bridge";
import type { UpdateOffer } from "../bridge/generated/UpdateOffer";
import { Button } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { Switch } from "../ui/Switch";
import { useAction } from "../ui/useAction";
import { SettingRow, SettingsSection } from "./parts";
import { useSettings } from "./useSettings";

const appInfo = (backend: Backend) => backend.appInfo();

/**
 * Updates (US-43, D-66): the switch for the check at launch and once a day,
 * the app's only network request (D-96); Check now, which looks at once,
 * even while the check is off, and offers what it finds; and the version
 * running. A failed Check now is reported here; a failed scheduled check is
 * not shown anywhere.
 */
export function UpdatesSection() {
  const backend = useBackend();
  const { settings, update } = useSettings();
  const info = useCommand(appInfo);
  const toggle = useAction();
  const check = useAction();
  // What the last Check now found: a newer version, or none.
  const [checked, setChecked] = useState<{ found: UpdateOffer | null } | null>(
    null,
  );
  const version = info.status === "ready" ? info.data.version : null;

  return (
    <SettingsSection title="Updates">
      <SettingRow
        label="Check for updates"
        description="Looks for a newer version on GitHub when Claudex History opens and once a day. It is the only network request the app makes, and it sends nothing about you or your sessions."
      >
        <Switch
          label="Automatically"
          checked={settings?.updateCheck ?? true}
          disabled={!settings}
          onChange={(updateCheck) => toggle.run(update({ updateCheck }))}
        />
      </SettingRow>
      {toggle.problem && (
        <NoticeBanner
          tone="error"
          title="The update check could not be changed"
        >
          {toggle.problem}
        </NoticeBanner>
      )}
      <SettingRow
        label={version ? `Claudex History ${version}` : "Claudex History"}
        description="Check now looks for a newer version at once, even while the check is off."
      >
        <Button
          disabled={check.busy}
          onClick={() => {
            setChecked(null);
            void check.run(backend.checkForUpdate(), (found) =>
              setChecked({ found }),
            );
          }}
        >
          {check.busy ? "Checking…" : "Check now"}
        </Button>
      </SettingRow>
      {checked && (
        <NoticeBanner tone={checked.found ? "info" : "success"}>
          {checked.found
            ? `Version ${checked.found.version} is available.`
            : "This is the newest version."}
        </NoticeBanner>
      )}
      {check.problem && (
        <NoticeBanner tone="error" title="Could not check for updates">
          {check.problem}
        </NoticeBanner>
      )}
    </SettingsSection>
  );
}
