import type { ReactNode } from "react";

type ListRowProps = {
  title: string;
  /** A second line, such as a snippet. */
  detail?: ReactNode;
  /** Trailing metadata, such as a time, in the monospace accent. */
  meta?: ReactNode;
  /** Something before the metadata, such as a source badge. */
  badge?: ReactNode;
  selected?: boolean;
  onSelect?: () => void;
};

/** One row of a list: a session, a hit, a project. */
export function ListRow({
  title,
  detail,
  meta,
  badge,
  selected = false,
  onSelect,
}: ListRowProps) {
  return (
    <button
      type="button"
      className="list-row"
      aria-current={selected ? "true" : undefined}
      onClick={onSelect}
    >
      <span className="list-row__title">{title}</span>
      <span>
        {badge} {meta && <span className="meta">{meta}</span>}
      </span>
      {detail && <span className="list-row__detail">{detail}</span>}
    </button>
  );
}
