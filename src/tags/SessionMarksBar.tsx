import type { SessionDetail } from "../bridge/generated/SessionDetail";
import { StarButton } from "./StarButton";
import { TagEditor } from "./TagEditor";
import { useMarks } from "./useMarks";

/** The open session's star and tags, in its transcript's header. */
export function SessionMarksBar({ detail }: { detail: SessionDetail }) {
  const marks = useMarks(detail.source, detail.id, detail);
  return (
    <div className="session-marks">
      <StarButton
        starred={marks.marks.starred}
        onToggle={() => void marks.toggleStar()}
      />
      <TagEditor marks={marks} />
    </div>
  );
}
