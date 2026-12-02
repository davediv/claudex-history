import { useState } from "react";

import { type Backend, useBackend, useCommand } from "../bridge";
import type { UpdateOffer } from "../bridge/generated/UpdateOffer";
import { Button } from "../ui/Button";
import { NoticeBanner, Problem } from "../ui/Feedback";
import { useAction } from "../ui/useAction";
import { SettingRow, SettingsSection, SettingSwitch } from "./parts";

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
  const info = useCommand(appInfo);
  const check = useAction();
  // What the last Check now found: a newer version, or none.
  const [checked, setChecked] = useState<{ found: UpdateOffer | null } | null>(
    null,
  );
  const version = info.status === "ready" ? info.data.version : null;

  return (
    <SettingsSection title="Updates">
      <SettingSwitch
        label="Check for updates"
        description="Looks for a newer version on GitHub when Claudex History opens and once a day. It is the only network request the app makes, and it sends nothing about you or your sessions."
        switchLabel="Automatically"
        setting="updateCheck"
      />
      <SettingRow
        label={version ? `Claudex History ${version}` : "Claudex History"}
        description="Check now looks for a newer version at once, even while the check is off."
      >
        <Button
          busy={check.busy}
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
      <Problem title="Could not check for updates" problem={check.problem} />
    </SettingsSection>
  );
}
