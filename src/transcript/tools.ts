// What a tool call's chip and detail show, worked out from the call alone.

import type { FileEdit } from "../bridge/generated/FileEdit";
import type { ToolCall } from "../bridge/generated/ToolCall";
import type { Unrecognised } from "../bridge/generated/Unrecognised";
import { plural } from "../ui/plural";

/** How many lines a call's file edits added and removed, across files. */
function diffCounts(edits: readonly FileEdit[]): {
  added: number;
  removed: number;
} {
  let added = 0;
  let removed = 0;
  for (const edit of edits) {
    for (const hunk of edit.hunks) {
      for (const line of hunk.lines) {
        if (line.op === "added") added += 1;
        else if (line.op === "removed") removed += 1;
      }
    }
  }
  return { added, removed };
}

/** What a chip notes after the tool's name and target. */
export type ChipNote =
  | { type: "diff"; added: number; removed: number }
  | { type: "status"; status: "passed" | "failed" };

/**
 * A call's note: the lines its edits added and removed, whether a command
 * passed or failed, or that any other call failed.
 */
export function chipNote(call: ToolCall): ChipNote | null {
  if (call.edits.length > 0) return { type: "diff", ...diffCounts(call.edits) };
  if (!call.output) return null;
  const failed = call.output.status === "failed";
  if (call.name === "command" || failed) {
    return { type: "status", status: failed ? "failed" : "passed" };
  }
  return null;
}

/** A note as words, for the chip's accessible name. */
export function noteText(note: ChipNote): string {
  if (note.type === "status") return note.status;
  return `${plural(note.added, "line")} added, ${note.removed} removed`;
}

/** What a record the reader could not read is called: its sort and type. */
export function recordLabel(record: Unrecognised): string {
  if (record.reason === "malformed") return "Malformed line";
  return record.recordType
    ? `Unknown record · ${record.recordType}`
    : "Unknown record";
}
