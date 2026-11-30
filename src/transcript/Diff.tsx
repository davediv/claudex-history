import type { DiffHunk } from "../bridge/generated/DiffHunk";
import type { DiffLine } from "../bridge/generated/DiffLine";
import type { FileChange } from "../bridge/generated/FileChange";
import type { FileEdit } from "../bridge/generated/FileEdit";
import { cx } from "../ui/cx";

const MARKS = { added: "+", removed: "−", context: " " } as const;

/** Each file a tool call changed, as a diff (US-10). */
export function Diff({ edits }: { edits: readonly FileEdit[] }) {
  return (
    <div className="diff">
      {edits.map((edit, at) => (
        <section key={at} className="diff__file" aria-label={fileLabel(edit)}>
          <h4 className="diff__path">{fileLabel(edit)}</h4>
          {edit.hunks.map((hunk, index) => (
            <Hunk key={index} hunk={hunk} />
          ))}
        </section>
      ))}
    </div>
  );
}

/** A run of changed lines, numbered in the file before and after. */
function Hunk({ hunk }: { hunk: DiffHunk }) {
  return (
    <div className="diff__hunk">
      {numbered(hunk).map(({ line, before, after }, at) => (
        <div key={at} className={cx("diff__line", `diff__line--${line.op}`)}>
          <span className="diff__number" aria-hidden="true">
            {before}
          </span>
          <span className="diff__number" aria-hidden="true">
            {after}
          </span>
          <span className="diff__text">
            {MARKS[line.op]} {line.text}
          </span>
        </div>
      ))}
    </div>
  );
}

/** Each line of `hunk` with its number before and after the change. */
function numbered(hunk: DiffHunk) {
  let before = hunk.oldStart;
  let after = hunk.newStart;
  return hunk.lines.map((line: DiffLine) => {
    const numbers = {
      line,
      before: line.op === "added" ? null : before,
      after: line.op === "removed" ? null : after,
    };
    if (line.op !== "added" && before !== null) before += 1;
    if (line.op !== "removed" && after !== null) after += 1;
    return numbers;
  });
}

/** A changed file's path, with how it changed when it was not edited. */
function fileLabel({ path, change }: FileEdit): string {
  return `${path}${changeNote(change)}`;
}

function changeNote(change: FileChange): string {
  switch (change.type) {
    case "created":
      return " (created)";
    case "deleted":
      return " (deleted)";
    case "moved":
      return ` → ${change.to}`;
    case "modified":
      return "";
  }
}
