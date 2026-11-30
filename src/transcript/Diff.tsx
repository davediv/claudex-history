import { useContext, useMemo } from "react";

import type { DiffHunk } from "../bridge/generated/DiffHunk";
import type { DiffLine } from "../bridge/generated/DiffLine";
import type { FileChange } from "../bridge/generated/FileChange";
import type { FileEdit } from "../bridge/generated/FileEdit";
import { cx } from "../ui/cx";
import { occurrences } from "../bridge/messages";
import { HitsContext } from "./find";
import { Marked } from "./Marked";

const MARKS = { added: "+", removed: "−", context: " " } as const;

/** Each file a tool call changed, as a diff (US-10). */
export function Diff({ edits }: { edits: readonly FileEdit[] }) {
  const { needle } = useContext(HitsContext);
  const files = useMemo(() => numbered(edits, needle), [edits, needle]);
  return (
    <div className="diff">
      {edits.map((edit, file) => (
        <section key={file} className="diff__file" aria-label={fileLabel(edit)}>
          <h4 className="diff__path">{fileLabel(edit)}</h4>
          {files[file].map((hunk, index) => (
            <div key={index} className="diff__hunk">
              {hunk.map(({ line, before, after, matchesBefore }, at) => (
                <div
                  key={at}
                  className={cx("diff__line", `diff__line--${line.op}`)}
                >
                  <span className="diff__number" aria-hidden="true">
                    {before}
                  </span>
                  <span className="diff__number" aria-hidden="true">
                    {after}
                  </span>
                  <span className="diff__text">
                    {MARKS[line.op]}{" "}
                    <Marked
                      text={line.text}
                      part="diff"
                      offset={matchesBefore}
                    />
                  </span>
                </div>
              ))}
            </div>
          ))}
        </section>
      ))}
    </div>
  );
}

/**
 * Each line of each hunk of `edits`, with its number in the file before and
 * after the change, and how many of find's matches of `needle` come before
 * it across the whole diff, in one pass.
 */
function numbered(edits: readonly FileEdit[], needle: string) {
  let matches = 0;
  return edits.map((edit) =>
    edit.hunks.map((hunk: DiffHunk) => {
      let before = hunk.oldStart;
      let after = hunk.newStart;
      return hunk.lines.map((line: DiffLine) => {
        const numbers = {
          line,
          before: line.op === "added" ? null : before,
          after: line.op === "removed" ? null : after,
          matchesBefore: matches,
        };
        if (line.op !== "added" && before !== null) before += 1;
        if (line.op !== "removed" && after !== null) after += 1;
        matches += occurrences(line.text, needle);
        return numbers;
      });
    }),
  );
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
