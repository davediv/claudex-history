import { useState } from "react";

import { useBackend } from "../bridge";
import type { SessionRow } from "../bridge/generated/SessionRow";
import { knownSource } from "../ui/sources";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { plural } from "../ui/plural";

type RemoveSessionDialogProps = {
  session: SessionRow;
  onRemoved: (session: SessionRow) => void;
  onCancel: () => void;
};

/**
 * Confirms taking one session out of the app (US-38): what goes, what
 * stays, and whether it can come back (D-20, D-51, D-108).
 */
export function RemoveSessionDialog({
  session,
  onRemoved,
  onCancel,
}: RemoveSessionDialogProps) {
  const backend = useBackend();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const vendor = knownSource(session.source)?.name ?? session.source;
  const goes =
    session.subagents > 0
      ? `Its index entries and archive copy are deleted, with its ${plural(session.subagents, "subagent")}.`
      : "Its index entries and archive copy are deleted.";
  return (
    <ConfirmDialog
      title={`Remove “${session.title ?? "Untitled session"}” from Claudex History?`}
      confirmLabel="Remove"
      busy={busy}
      problem={problem}
      onCancel={onCancel}
      onConfirm={() => {
        setBusy(true);
        setProblem(null);
        backend.removeSession(session.source, session.id).then(
          () => onRemoved(session),
          (error: Error) => {
            setBusy(false);
            setProblem(error.message);
          },
        );
      }}
    >
      <p>{goes}</p>
      {session.state === "sourceDeleted" ? (
        <p>
          Its source file is already gone, so once removed it cannot be
          restored.
        </p>
      ) : (
        <p>
          Its file in {vendor}’s store is not touched, and it is not indexed
          again. You can restore it from Settings while that file is there.
        </p>
      )}
    </ConfirmDialog>
  );
}
