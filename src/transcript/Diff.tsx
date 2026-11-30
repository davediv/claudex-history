import { useContext } from "react";

import type { DiffHunk } from "../bridge/generated/DiffHunk";
import type { DiffLine } from "../bridge/generated/DiffLine";
import type { FileChange } from "../bridge/generated/FileChange";
import type { FileEdit } from "../bridge/generated/FileEdit";
import { cx } from "../ui/cx";
import { HitsContext, occurrences } from "./find";
import { Marked } from "./Marked";

const MARKS = { added: "+", removed: "−", context: " " } as const;

/** Each file a tool call changed, as a diff (US-10). */
export function Diff({ edits }: { edits: readonly FileEdit[] }) {
  const { needle } = useContext(HitsContext);
  // Each hunk's first match is numbered after every match before it.
  const offsets = edits.map((edit) => edit.hunks.map(() => 0));
  let matches = 0;
  edits.forEach((edit, file) =>
    edit.hunks.forEach((hunk, index) => {
      offsets[file][index] = matches;
      for (const line of hunk.lines) matches += occurrences(line.text, needle);
    }),
  );
  return (
    <div className="diff">
      {edits.map((edit, at) => (
        <section key={at} className="diff__file" aria-label={fileLabel(edit)}>
          <h4 className="diff__path">{fileLabel(edit)}</h4>
          {edit.hunks.map((hunk, index) => (
            <Hunk
              key={index}
              hunk={hunk}
              needle={needle}
              offset={offsets[at][index]}
            />
          ))}
        </section>
      ))}
    </div>
  );
}

/** A run of changed lines, numbered in the file before and after. */
function Hunk({
  hunk,
  needle,
  offset,
}: {
  hunk: DiffHunk;
  needle: string;
  /** How many matches come before this hunk's. */
  offset: number;
}) {
  return (
    <div className="diff__hunk">
      {numbered(hunk, needle, offset).map(
        ({ line, before, after, matchesBefore }, at) => (
          <div key={at} className={cx("diff__line", `diff__line--${line.op}`)}>
            <span className="diff__number" aria-hidden="true">
              {before}
            </span>
            <span className="diff__number" aria-hidden="true">
              {after}
            </span>
            <span className="diff__text">
              {MARKS[line.op]}{" "}
              <Marked text={line.text} part="diff" offset={matchesBefore} />
            </span>
          </div>
        ),
      )}
    </div>
  );
}

/**
 * Each line of `hunk` with its number before and after the change, and how
 * many of find's matches come before it.
 */
function numbered(hunk: DiffHunk, needle: string, offset: number) {
  let before = hunk.oldStart;
  let after = hunk.newStart;
  let matches = offset;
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
