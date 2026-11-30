import { useCallback } from "react";

import { type Backend, useBackend, useCommand } from "../bridge";
import type { ProjectSummary } from "../bridge/generated/ProjectSummary";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { plural } from "../ui/plural";

type ExcludeProjectDialogProps = {
  project: ProjectSummary;
  onExcluded: (project: ProjectSummary) => void;
  onCancel: () => void;
};

/**
 * Confirms keeping a project out of the app (US-39): how many sessions'
 * copies go, that none from its repository is read again, and that it can
 * be included again (D-51, D-108).
 */
export function ExcludeProjectDialog({
  project,
  onExcluded,
  onCancel,
}: ExcludeProjectDialogProps) {
  const backend = useBackend();
  // How many sessions excluding it deletes, shown before it is confirmed.
  const countSessions = useCallback(
    (current: Backend) => current.projectSessionCount(project.id),
    [project.id],
  );
  const counted = useCommand(countSessions);
  const count = counted.status === "ready" ? counted.data : null;
  const problem = counted.status === "failed" ? counted.error.message : null;

  return (
    <ConfirmDialog
      title={`Exclude “${project.name}” from Claudex History?`}
      confirmLabel="Exclude"
      confirmDisabled={count === null}
      problem={problem}
      onCancel={onCancel}
      onConfirm={() =>
        backend.excludeProject(project.id).then(() => onExcluded(project))
      }
    >
      <p>
        {count === null
          ? "Counting its sessions…"
          : `The app’s copies of ${plural(count, "session")} in this project will be deleted, index entries and archive copies alike.`}
      </p>
      <p>
        No session started anywhere in {project.root}, a subfolder or worktree
        included, will be indexed or archived again, from Claude Code or Codex.
        Their own files are not touched. You can include the project again from
        Settings.
      </p>
    </ConfirmDialog>
  );
}
