import type { Source } from "../bridge/generated/Source";

const KNOWN: Record<string, { name: string; short: string }> = {
  claudeCode: { name: "Claude Code", short: "CC" },
  codex: { name: "Codex", short: "CX" },
};

/** Which source a session came from, as a short coloured badge. */
export function SourceBadge({ source }: { source: Source }) {
  const known = KNOWN[source];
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
