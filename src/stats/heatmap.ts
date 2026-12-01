// The activity heatmap's layout (US-37): the period's days in weeks, Monday
// first, each with its count and its shade.

import type { ActivityDay } from "../bridge/generated/ActivityDay";
import { bucketStart, nextBucket, type Period } from "./period";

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
 * four by its share of the busiest day's `counted`.
 */
export function cellsOf(
  days: readonly ActivityDay[],
  period: Period,
  counted: Counted,
): Cell[] {
  if (days.length === 0 && (period.from === null || period.to === null)) {
    return [];
  }
  const from = period.from ?? days[0].day;
  const to = period.to ?? days[days.length - 1].day;
  const held = new Map(days.map((day) => [day.day, day]));
  const most = Math.max(1, ...days.map((day) => day[counted]));
  const cells: Cell[] = [];
  let week = 0;
  for (
    let monday = bucketStart("week", from);
    monday <= to && week < MOST_WEEKS;
    monday = nextBucket("week", monday), week += 1
  ) {
    let day = monday;
    for (let weekday = 0; weekday < 7; weekday += 1) {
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
      day = nextBucket("day", day);
    }
  }
  return cells;
}
