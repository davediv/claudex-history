import type { Source } from "../bridge/generated/Source";
import { knownSource } from "./sources";

/** Which source a session came from, as a short coloured badge. */
export function SourceBadge({ source }: { source: Source }) {
  const known = knownSource(source);
  const name = known?.name ?? source;
  return (
    <span
      className={`source-badge source-badge--${known ? source : "other"}`}
      role="img"
      aria-label={name}
      title={name}
    >
      {known?.short ?? source.slice(0, 2).toUpperCase()}
    </span>
  );
}
