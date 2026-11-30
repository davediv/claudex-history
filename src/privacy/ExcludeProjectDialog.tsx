import { useEffect, useState } from "react";

import { useBackend } from "../bridge";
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
  const [count, setCount] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    backend.projectSessionCount(project.id).then(
      (count) => live && setCount(count),
      (error: Error) => live && setProblem(error.message),
    );
    return () => {
      live = false;
    };
  }, [backend, project.id]);

  return (
    <ConfirmDialog
      title={`Exclude “${project.name}” from Claudex History?`}
      confirmLabel="Exclude"
      busy={busy}
      confirmDisabled={count === null}
      problem={problem}
      onCancel={onCancel}
      onConfirm={() => {
        setBusy(true);
        setProblem(null);
        backend.excludeProject(project.id).then(
          () => onExcluded(project),
          (error: Error) => {
            setBusy(false);
            setProblem(error.message);
          },
        );
      }}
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
