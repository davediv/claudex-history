import { type ReactNode, useId } from "react";

import { Problem } from "../ui/Feedback";
import { Switch } from "../ui/Switch";
import { useAction } from "../ui/useAction";
import { SWITCHED, useSettings } from "./useSettings";

type SectionProps = { title: string; children: ReactNode };

/** One section of the settings screen, under its heading. */
export function SettingsSection({ title, children }: SectionProps) {
  const id = useId();
  return (
    <section className="settings__section" aria-labelledby={id}>
      <h3 id={id} className="settings__section-title">
        {title}
      </h3>
      {children}
    </section>
  );
}

type RowProps = {
  label: string;
  description?: ReactNode;
  children: ReactNode;
};

/** One setting: what it is, what it does, and its control. */
export function SettingRow({ label, description, children }: RowProps) {
  return (
    <div className="settings__row">
      <div className="settings__row-text">
        <div className="settings__row-label">{label}</div>
        {description && (
          <div className="settings__row-description">{description}</div>
        )}
      </div>
      <div className="settings__row-control">{children}</div>
    </div>
  );
}

type SettingSwitchProps = Omit<RowProps, "children"> & {
  /** What the switch itself says. */
  switchLabel: string;
  setting: keyof typeof SWITCHED;
};

/**
 * A setting that is on or off: its row, with the switch that turns it, and
 * beneath it why a change failed, when one did.
 */
export function SettingSwitch({
  label,
  description,
  switchLabel,
  setting,
}: SettingSwitchProps) {
  const { settings, update } = useSettings();
  const { problem, run } = useAction();
  return (
    <>
      <SettingRow label={label} description={description}>
        <Switch
          label={switchLabel}
          checked={settings?.[setting] ?? SWITCHED[setting].initial}
          disabled={!settings}
          onChange={(on) => void run(update({ [setting]: on }))}
        />
      </SettingRow>
      <Problem title={SWITCHED[setting].failed} problem={problem} />
    </>
  );
}
