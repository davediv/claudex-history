import { formatAgo, formatFull } from "./time";

/**
 * How long ago the moment `time` (RFC 3339) was, compactly ("3h"), in the
 * monospace accent, with the moment in full as its tooltip.
 */
export function Ago({ time }: { time: string }) {
  return (
    <time className="meta" dateTime={time} title={formatFull(time)}>
      {formatAgo(time)}
    </time>
  );
}
