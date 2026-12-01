// How a project's timeline groups its sessions: by the local day they were
// last active, newest first (US-26, D-54).

import type { SessionRow } from "../bridge/generated/SessionRow";

/** One day of a timeline, and its sessions, newest first. */
export type TimelineDay = { key: string; label: string; rows: SessionRow[] };

const DAY = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
});

const DAY_OF_YEAR = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
  year: "numeric",
});

/** `time`'s local day, as YYYY-MM-DD. */
function localDay(time: Date): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${time.getFullYear()}-${pad(time.getMonth() + 1)}-${pad(time.getDate())}`;
}

/** What a day's heading says: Today, Yesterday, or its date. */
export function dayLabel(day: Date, now: Date = new Date()): string {
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (localDay(day) === localDay(now)) return "Today";
  if (localDay(day) === localDay(yesterday)) return "Yesterday";
  return day.getFullYear() === now.getFullYear()
    ? DAY.format(day)
    : DAY_OF_YEAR.format(day);
}

/**
 * `rows`, newest first, grouped by the local day each was last active, both
 * sources interleaved; a session never active comes last, undated.
 */
export function groupByDay(
  rows: readonly SessionRow[],
  now: Date = new Date(),
): TimelineDay[] {
  const days: TimelineDay[] = [];
  for (const row of rows) {
    const time = row.lastActive ? new Date(row.lastActive) : null;
    const key = time ? localDay(time) : "undated";
    let day = days.find((each) => each.key === key);
    if (!day) {
      day = {
        key,
        label: time ? dayLabel(time, now) : "Undated",
        rows: [],
      };
      days.push(day);
    }
    day.rows.push(row);
  }
  return days;
}
