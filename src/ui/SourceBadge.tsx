import type { Source } from "../bridge/generated/Source";
import { knownSource } from "./sources";

/**
 * Which source a session came from: its product's icon, or the first two
 * letters of its id for a source not known.
 */
export function SourceBadge({
  source,
  hidden,
}: {
  source: Source;
  /** Only seen, in a row whose name already says its source. */
  hidden?: boolean;
}) {
  const known = knownSource(source);
  if (known) {
    return (
      <img
        className="source-badge source-badge--icon"
        src={known.icon}
        alt={known.name}
        aria-hidden={hidden || undefined}
        title={known.name}
        draggable={false}
      />
    );
  }
  return (
    <span
      className="source-badge source-badge--letters"
      role="img"
      aria-label={source}
      aria-hidden={hidden || undefined}
      title={source}
    >
      {source.slice(0, 2).toUpperCase()}
    </span>
  );
}
