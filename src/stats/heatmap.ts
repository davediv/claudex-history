// The activity heatmap's layout (US-37): the period's days in weeks, Monday
// first, each with its count and its shade.

import type { ActivityDay } from "../bridge/generated/ActivityDay";
import { dateOf, dayOf, mondayOf } from "../ui/time";
import type { Period } from "./period";

/** What the heatmap counts. */
export type Counted = "sessions" | "prompts";

/** One day's cell: its column, row, counts and shade (0 for none). */
export type Cell = {
  day: string;
  week: number;
  weekday: number;
  sessions: number;
  prompts: number;
  level: 0 | 1 | 2 | 3 | 4;
};

/** The most weeks a heatmap lays out: some years of them. */
const MOST_WEEKS = 260;

/**
 * Every day of `period` — or from the first to the last of `days` where it
 * has no bound — in weeks from Monday, each with its counts and a shade of
 * four by its share of the busiest day's `counted`. A period longer than
 * the most weeks a heatmap lays out shows its last ones, up to its end.
 */
export function cellsOf(
  days: readonly ActivityDay[],
  period: Period,
  counted: Counted,
): Cell[] {
  if (days.length === 0 && (period.from === null || period.to === null)) {
    return [];
  }
  const to = period.to ?? days[days.length - 1].day;
  // From the Monday of the first day's week, or of the earliest week shown
  // when that is later.
  const earliest = mondayOf(dateOf(to));
  earliest.setDate(earliest.getDate() - 7 * (MOST_WEEKS - 1));
  const firstDay = period.from ?? days[0].day;
  const firstMonday = mondayOf(dateOf(firstDay));
  const date = firstMonday < earliest ? earliest : firstMonday;
  const from = firstMonday < earliest ? dayOf(earliest) : firstDay;

  const held = new Map<string, ActivityDay>();
  let most = 1;
  for (const day of days) {
    if (day.day < from || day.day > to) continue;
    held.set(day.day, day);
    most = Math.max(most, day[counted]);
  }
  const cells: Cell[] = [];
  for (let week = 0; dayOf(date) <= to; week += 1) {
    for (let weekday = 0; weekday < 7; weekday += 1) {
      const day = dayOf(date);
      if (day >= from && day <= to) {
        const found = held.get(day);
        const value = found ? found[counted] : 0;
        cells.push({
          day,
          week,
          weekday,
          sessions: found?.sessions ?? 0,
          prompts: found?.prompts ?? 0,
          level:
            value === 0
              ? 0
              : (Math.min(4, Math.ceil((value / most) * 4)) as Cell["level"]),
        });
      }
      date.setDate(date.getDate() + 1);
    }
  }
  return cells;
}
