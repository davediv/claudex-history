// Times as the interface shows them: how long ago, in full, the time of day
// and the dates the timeline and the stats screen read, all in one locale's
// words; and the local days they count in.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const WEEK = 7 * DAY;

/**
 * How long before `now` the moment `time` (RFC 3339) was, compactly: "now",
 * "5m", "3h", "2d" and "4w" up to five weeks, then the date, with its year
 * when it is not this year's.
 */
export function formatAgo(time: string, now: number = Date.now()): string {
  const then = new Date(time);
  const since = now - then.getTime();
  if (since < MINUTE) return "now";
  if (since < HOUR) return `${Math.floor(since / MINUTE)}m`;
  if (since < DAY) return `${Math.floor(since / HOUR)}h`;
  if (since < WEEK) return `${Math.floor(since / DAY)}d`;
  if (since < 5 * WEEK) return `${Math.floor(since / WEEK)}w`;
  const sameYear = then.getFullYear() === new Date(now).getFullYear();
  return (sameYear ? DATE : DATE_AND_YEAR).format(then);
}

// Each list row, message and chart formats dates: the formats are built
// once. Dates read in US English; the time of day is on the 24-hour clock.
const DATE = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
});
const DATE_AND_YEAR = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
});
const WEEKDAY_DATE = new Intl.DateTimeFormat("en-US", {
  weekday: "short",
  month: "short",
  day: "numeric",
});
const WEEKDAY_DATE_AND_YEAR = new Intl.DateTimeFormat("en-US", {
  weekday: "short",
  month: "short",
  day: "numeric",
  year: "numeric",
});
const MONTH = new Intl.DateTimeFormat("en-US", { month: "short" });
const MONTH_AND_YEAR = new Intl.DateTimeFormat("en-US", {
  month: "short",
  year: "numeric",
});
const FULL = new Intl.DateTimeFormat("en-US", {
  dateStyle: "medium",
  timeStyle: "short",
});
const CLOCK = new Intl.DateTimeFormat("en-GB", {
  hour: "2-digit",
  minute: "2-digit",
});

/** `time` (RFC 3339) in full, for a tooltip. */
export function formatFull(time: string): string {
  return FULL.format(new Date(time));
}

/** The time of day `time` (RFC 3339) fell at, such as "14:05". */
export function formatClock(time: string): string {
  return CLOCK.format(new Date(time));
}

/** A local date as a week's start reads it: "Nov 24". */
export function formatDate(date: Date): string {
  return DATE.format(date);
}

/** A local date with its year, as another year's day reads: "Sep 14, 2025". */
export function formatDateAndYear(date: Date): string {
  return DATE_AND_YEAR.format(date);
}

/** A local date as a day's heading or a day's bar reads it: "Tue, Nov 24". */
export function formatDay(date: Date): string {
  return WEEKDAY_DATE.format(date);
}

/** A local date in full, as a heatmap's day reads it: "Tue, Nov 24, 2026". */
export function formatLongDay(date: Date): string {
  return WEEKDAY_DATE_AND_YEAR.format(date);
}

/** The month a local date is in, as a heatmap's column reads it: "Nov". */
export function formatMonth(date: Date): string {
  return MONTH.format(date);
}

/** The month and year of a local date, as a month's bar reads: "Nov 2026". */
export function formatMonthAndYear(date: Date): string {
  return MONTH_AND_YEAR.format(date);
}

/** `date`'s local day, as YYYY-MM-DD. */
export function dayOf(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** The local date, at its start, that a YYYY-MM-DD day names. */
export function dateOf(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year, month - 1, date);
}

/** The start of the Monday of the local week `date` is in, Monday first. */
export function mondayOf(date: Date): Date {
  const monday = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  monday.setDate(monday.getDate() - ((monday.getDay() + 6) % 7));
  return monday;
}
