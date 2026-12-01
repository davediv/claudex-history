import type { SessionRow } from "../bridge/generated/SessionRow";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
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
  const marks = useMarks(row);
  return (
    <Dialog
      title={`Tags for “${sessionTitle(row)}”`}
      className="tags-dialog"
      onClose={onClose}
      actions={<Button onClick={onClose}>Done</Button>}
    >
      <TagEditor marks={marks} />
    </Dialog>
  );
}
