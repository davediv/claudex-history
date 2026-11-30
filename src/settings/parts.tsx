import { type ReactNode, useId } from "react";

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
