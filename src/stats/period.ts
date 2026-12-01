// The period the stats screen reads (US-35): a preset or two days of the
// person's choosing, in local days, split by day, week or month.

import type { Bucket } from "../bridge/generated/Bucket";
import type { DayRange } from "../bridge/generated/DayRange";
import {
  dateOf,
  dayOf,
  formatDate,
  formatDay,
  formatMonthAndYear,
} from "../ui/time";

/** A period the person can choose at once. */
export type Preset = "7d" | "30d" | "12m" | "all" | "custom";

export const PRESETS: readonly { value: Preset; label: string }[] = [
  { value: "7d", label: "7 days" },
  { value: "30d", label: "30 days" },
  { value: "12m", label: "12 months" },
  { value: "all", label: "All time" },
  { value: "custom", label: "Dates" },
];

export const BUCKETS: readonly { value: Bucket; label: string }[] = [
  { value: "day", label: "Day" },
  { value: "week", label: "Week" },
  { value: "month", label: "Month" },
];

/** First and last local days, each YYYY-MM-DD, or null for no bound. */
export type Period = DayRange;

/** The days `preset` covers up to `today`, or `custom`'s for Dates. */
export function periodOf(
  preset: Preset,
  custom: Period,
  today: Date = new Date(),
): Period {
  const back = (days: number) => {
    const day = new Date(today);
    day.setDate(today.getDate() - days);
    return dayOf(day);
  };
  switch (preset) {
    case "7d":
      return { from: back(6), to: dayOf(today) };
    case "30d":
      return { from: back(29), to: dayOf(today) };
    case "12m":
      return {
        from: dayOf(new Date(today.getFullYear(), today.getMonth() - 11, 1)),
        to: dayOf(today),
      };
    case "all":
      return { from: null, to: null };
    case "custom": {
      const from = custom.from || null;
      const to = custom.to || null;
      // Two days chosen the wrong way round still make the period between.
      return from && to && from > to ? { from: to, to: from } : { from, to };
    }
  }
}

/** The first year a chosen day can be in: none of either tool is older. */
const FIRST_YEAR = 1970;

/**
 * Whether `value` is a day a period can start or end on: a real day, as
 * YYYY-MM-DD, of 1970 or later. A date field being typed in passes through
 * days that are not, such as the year 0002 on the way to 2025.
 */
export function isPeriodDay(value: string): boolean {
  const match = /^(\d{4})-\d{2}-\d{2}$/.exec(value);
  return (
    match !== null &&
    Number(match[1]) >= FIRST_YEAR &&
    dayOf(dateOf(value)) === value
  );
}

/** How a day, week or month starting on `start` (YYYY-MM-DD) reads. */
export function bucketLabel(bucket: Bucket, start: string): string {
  const date = dateOf(start);
  if (bucket === "month") return formatMonthAndYear(date);
  if (bucket === "week") return `Week of ${formatDate(date)}`;
  return formatDay(date);
}
