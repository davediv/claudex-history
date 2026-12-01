import { useId, useRef, useState } from "react";

import { useBackend } from "../bridge";
import type { ExportOptions } from "../bridge/generated/ExportOptions";
import type { Source } from "../bridge/generated/Source";
import { Button } from "../ui/Button";
import { NoticeBanner } from "../ui/Feedback";
import { useModal } from "../ui/modal";
import { Switch } from "../ui/Switch";
import { useAction } from "../ui/useAction";
import "./export.css";

/**
 * What an export holds until the person changes it. Masking is on each time
 * the dialog opens (NFR-13): turning it off holds for that export only.
 */
const DEFAULT_OPTIONS: ExportOptions = {
  toolCalls: true,
  thinking: false,
  mask: true,
};

type ExportDialogProps = {
  source: Source;
  id: string;
  /** The session's title, as the transcript's header shows it. */
  title: string;
  onClose: () => void;
};

/** What the last action did, once it did it. */
type Done = { action: "copy" } | { action: "save"; path: string };

/**
 * Exports the open session as Markdown, the only format (US-31, D-83): with
 * its tool calls or without, its thinking or without, its likely secrets
 * masked or not (US-32), onto the clipboard or into a file the person picks.
 * It says where a file was saved, or why it could not be.
 */
export function ExportDialog({
  source,
  id,
  title,
  onClose,
}: ExportDialogProps) {
  const backend = useBackend();
  const [options, setOptions] = useState(DEFAULT_OPTIONS);
  const [done, setDone] = useState<Done | null>(null);
  const [last, setLast] = useState<Done["action"] | null>(null);
  const action = useAction();
  const dialog = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const onKeyDown = useModal(dialog, onClose);

  function change(next: Partial<ExportOptions>) {
    setOptions((current) => ({ ...current, ...next }));
    setDone(null);
  }

  function run<T>(
    kind: Done["action"],
    work: Promise<T>,
    then: (value: T) => void,
  ) {
    setDone(null);
    setLast(kind);
    void action.run(work, then);
  }

  function copy() {
    run(
      "copy",
      backend
        .sessionMarkdown(source, id, options)
        .then((markdown) => navigator.clipboard.writeText(markdown)),
      () => setDone({ action: "copy" }),
    );
  }

  function save() {
    run("save", backend.saveSessionMarkdown(source, id, options), (path) => {
      if (path !== null) setDone({ action: "save", path });
    });
  }

  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !action.busy) onClose();
      }}
    >
      <div
        ref={dialog}
        className="confirm export-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onKeyDown={onKeyDown}
      >
        <h2 id={titleId} className="confirm__title">
          Export as Markdown
        </h2>
        <div className="confirm__body">
          <p className="export-dialog__session">{title}</p>
          <div
            className="export-dialog__options"
            role="group"
            aria-label="What the export holds"
          >
            <Switch
              label="Include tool calls"
              checked={options.toolCalls}
              disabled={action.busy}
              onChange={(toolCalls) => change({ toolCalls })}
            />
            <Switch
              label="Include thinking"
              checked={options.thinking}
              disabled={action.busy}
              onChange={(thinking) => change({ thinking })}
            />
            <Switch
              label="Mask secrets"
              checked={options.mask}
              disabled={action.busy}
              onChange={(mask) => change({ mask })}
            />
          </div>
          <p>
            {options.toolCalls
              ? "Tool calls come with their input and output, file edits as diffs, and the transcripts of the subagents they started."
              : "Only what you and the agent said is exported."}
          </p>
          <p className="export-dialog__mask">
            {options.mask
              ? "Likely API keys, tokens, private keys and passwords are replaced with a placeholder. Masking may miss some, so check before you share."
              : "Secrets are exported as they are. Turn masking back on before you share this."}
          </p>
        </div>
        {done && (
          <NoticeBanner tone="success">
            {done.action === "copy"
              ? "Copied the session to the clipboard."
              : `Saved to ${done.path}`}
          </NoticeBanner>
        )}
        {action.problem && (
          <NoticeBanner
            tone="error"
            title={
              last === "save"
                ? "The session could not be saved"
                : "The session could not be copied"
            }
          >
            {action.problem}
          </NoticeBanner>
        )}
        <div className="confirm__actions">
          <Button disabled={action.busy} onClick={onClose}>
            Close
          </Button>
          <Button disabled={action.busy} onClick={copy}>
            Copy
          </Button>
          <Button variant="primary" disabled={action.busy} onClick={save}>
            Save to file…
          </Button>
        </div>
      </div>
    </div>
  );
}
