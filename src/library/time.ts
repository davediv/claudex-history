// How long ago something happened, as the library's rows show it.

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
  return then.toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    year: sameYear ? undefined : "numeric",
  });
}

/** `time` (RFC 3339) in full, for a tooltip. */
export function formatFull(time: string): string {
  return new Date(time).toLocaleString("en-US", {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

/** The time of day `time` (RFC 3339) fell at, such as "14:05". */
export function formatClock(time: string): string {
  return new Date(time).toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
  });
}
