// The period the stats screen reads (US-35): a preset or two days of the
// person's choosing, in local days, split by day, week or month.

import type { Bucket } from "../bridge/generated/Bucket";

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
export type Period = { from: string | null; to: string | null };

/** `date`'s local day, as YYYY-MM-DD. */
export function dayOf(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** The local date a YYYY-MM-DD day names. */
function dateOf(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year, month - 1, date);
}

/** The first day of the day, week (from Monday) or month `day` is in. */
export function bucketStart(bucket: Bucket, day: string): string {
  if (bucket === "day") return day;
  if (bucket === "month") return `${day.slice(0, 8)}01`;
  const date = dateOf(day);
  date.setDate(date.getDate() - ((date.getDay() + 6) % 7));
  return dayOf(date);
}

/** The first day of the day, week or month after the one from `start`. */
export function nextBucket(bucket: Bucket, start: string): string {
  const date = dateOf(start);
  if (bucket === "month")
    return dayOf(new Date(date.getFullYear(), date.getMonth() + 1, 1));
  date.setDate(date.getDate() + (bucket === "week" ? 7 : 1));
  return dayOf(date);
}

/** The most days, weeks or months a chart spreads its bars across. */
const MOST_BUCKETS = 1_200;

/**
 * Every day, week or month from `period`'s start to its end — or from the
 * first to the last of `starts` where it has no bound — so a chart's bars
 * stand where their time is, the empty ones included. Past a few years of
 * days, only the buckets with usage are given.
 */
export function bucketsOf(
  bucket: Bucket,
  period: Period,
  starts: readonly string[],
): string[] {
  if (starts.length === 0) return [];
  const first = bucketStart(bucket, period.from ?? starts[0]);
  const last = bucketStart(bucket, period.to ?? starts[starts.length - 1]);
  const all: string[] = [];
  for (let at = first; at <= last; at = nextBucket(bucket, at)) {
    all.push(at);
    if (all.length > MOST_BUCKETS) return [...starts];
  }
  return all;
}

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
    case "custom":
      return { from: custom.from || null, to: custom.to || null };
  }
}

const DAY = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
});
const SHORT = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
});
const MONTH = new Intl.DateTimeFormat("en-GB", {
  month: "short",
  year: "numeric",
});

/** How a day, week or month starting on `start` (YYYY-MM-DD) reads. */
export function bucketLabel(bucket: Bucket, start: string): string {
  const [year, month, day] = start.split("-").map(Number);
  const date = new Date(year, month - 1, day);
  if (bucket === "month") return MONTH.format(date);
  if (bucket === "week") return `Week of ${SHORT.format(date)}`;
  return DAY.format(date);
}
