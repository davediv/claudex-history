import type { ReactNode } from "react";

import { IconButton } from "./Button";
import { CloseIcon } from "./icons";
import { clamp } from "./range";

type EmptyStateProps = {
  title: string;
  description?: ReactNode;
  action?: ReactNode;
};

/** What a pane shows when it has nothing to show. */
export function EmptyState({ title, description, action }: EmptyStateProps) {
  return (
    <div className="empty-state">
      <p className="empty-state__title">{title}</p>
      {description && <p className="empty-state__description">{description}</p>}
      {action}
    </div>
  );
}

type ProgressIndicatorProps = {
  /** What is in progress. */
  label: string;
  /** How far, from 0 to 1; leave out when unknown. */
  value?: number;
};

/** How far a job has got, or that it is running when that is unknown. */
export function ProgressIndicator({ label, value }: ProgressIndicatorProps) {
  const percent =
    value === undefined ? undefined : Math.round(clamp(value, 0, 1) * 100);
  return (
    <div
      className={
        percent === undefined ? "progress progress--indeterminate" : "progress"
      }
    >
      <span className="progress__label">{label}</span>
      <div
        className="progress__track"
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
      >
        <div
          className="progress__bar"
          style={percent === undefined ? undefined : { width: `${percent}%` }}
        />
      </div>
    </div>
  );
}

/**
 * A polite live region that stays in the page, so a screen reader reads out
 * each new thing it says (D-90). It is not seen: what it says is on screen
 * already, in the screen's own words.
 */
export function Announcement({ text }: { text: string }) {
  return (
    <p className="visually-hidden" role="status">
      {text}
    </p>
  );
}

type NoticeBannerProps = {
  tone?: "info" | "success" | "warning" | "error";
  title?: string;
  children: ReactNode;
  action?: ReactNode;
  onDismiss?: () => void;
};

/** A message across a pane. An error is announced at once. */
export function NoticeBanner({
  tone = "info",
  title,
  children,
  action,
  onDismiss,
}: NoticeBannerProps) {
  return (
    <div
      className={`notice notice--${tone}`}
      role={tone === "error" ? "alert" : "status"}
    >
      <div className="notice__body">
        {title && <div className="notice__title">{title}</div>}
        <div>{children}</div>
      </div>
      {action}
      {onDismiss && (
        <IconButton label="Dismiss" icon={<CloseIcon />} onClick={onDismiss} />
      )}
    </div>
  );
}

/**
 * Why something failed, under `title`, announced at once as an error
 * banner; nothing while there is no `problem`.
 */
export function Problem({
  title,
  problem,
}: {
  title?: string;
  problem: string | null | undefined;
}) {
  return problem ? (
    <NoticeBanner tone="error" title={title}>
      {problem}
    </NoticeBanner>
  ) : null;
}
