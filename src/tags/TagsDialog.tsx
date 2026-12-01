import { useId, useRef } from "react";

import type { SessionRow } from "../bridge/generated/SessionRow";
import { Button } from "../ui/Button";
import { useModal } from "../ui/modal";
import { sessionTitle } from "../ui/titles";
import { TagEditor } from "./TagEditor";
import { useMarks } from "./useMarks";

/** A list row's tags, to add to and take off, from its menu (US-34). */
export function TagsDialog({
  row,
  onClose,
}: {
  row: SessionRow;
  onClose: () => void;
}) {
  const marks = useMarks(row.source, row.id, row);
  const dialog = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const onKeyDown = useModal(dialog, onClose);
  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialog}
        className="confirm tags-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onKeyDown={onKeyDown}
      >
        <h2 id={titleId} className="confirm__title">
          Tags for “{sessionTitle(row)}”
        </h2>
        <div className="confirm__body">
          <TagEditor marks={marks} />
        </div>
        <div className="confirm__actions">
          <Button onClick={onClose}>Done</Button>
        </div>
      </div>
    </div>
  );
}
