// How a project's timeline groups its sessions: by the local day they were
// last active, newest first (US-26, D-54).

import type { SessionRow } from "../bridge/generated/SessionRow";
import { dayOf, formatDateAndYear, formatDay } from "../ui/time";

/** One day of a timeline, and its sessions, newest first. */
export type TimelineDay = { key: string; label: string; rows: SessionRow[] };

/** What a day's heading says: Today, Yesterday, or its date. */
export function dayLabel(day: Date, now: Date = new Date()): string {
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (dayOf(day) === dayOf(now)) return "Today";
  if (dayOf(day) === dayOf(yesterday)) return "Yesterday";
  return day.getFullYear() === now.getFullYear()
    ? formatDay(day)
    : formatDateAndYear(day);
}

/**
 * `rows`, newest first, grouped by the local day each was last active, both
 * sources interleaved; a session never active comes last, undated. Being
 * newest first, a day's rows are next to each other, so each row joins the
 * last day or starts the next.
 */
export function groupByDay(
  rows: readonly SessionRow[],
  now: Date = new Date(),
): TimelineDay[] {
  const days: TimelineDay[] = [];
  for (const row of rows) {
    const time = row.lastActive ? new Date(row.lastActive) : null;
    const key = time ? dayOf(time) : "undated";
    let day = days.at(-1);
    if (day?.key !== key) {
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
