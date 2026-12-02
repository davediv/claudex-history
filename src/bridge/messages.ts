// What a message shows, as the core reads it for the transcript and for
// find: the parts of a tool call, the text each part holds, and what each
// sort of context is called. The mock backend serves find and exports from
// these, and the transcript renders by them.

import type { ContextKind } from "./generated/ContextKind";
import type { FileEdit } from "./generated/FileEdit";
import type { FindPart } from "./generated/FindPart";
import type { Message } from "./generated/Message";
import type { ToolCall } from "./generated/ToolCall";
import type { ToolOutput } from "./generated/ToolOutput";

/** How each sort of context is labelled (D-77). */
export const CONTEXT_LABELS: Record<ContextKind, string> = {
  systemReminder: "System reminder",
  hookOutput: "Hook output",
  commandWrapper: "Command",
  environment: "Environment",
  developer: "Developer message",
  other: "Context",
};

/**
 * What a call shows for its input, as the core searches it: the command it
 * ran, the files its edits changed, or its input as recorded (a string as
 * is, anything else as JSON).
 */
export function callInput(
  call: ToolCall,
):
  | { part: "command"; text: string }
  | { part: "diff"; edits: readonly FileEdit[] }
  | { part: "input"; text: string } {
  if (call.command !== null) return { part: "command", text: call.command };
  if (call.edits.length > 0) return { part: "diff", edits: call.edits };
  const input = call.input;
  return {
    part: "input",
    text: typeof input === "string" ? input : JSON.stringify(input, null, 2),
  };
}

/** The output a message carries, if it is a tool's. */
export function outputOf(message: Message): ToolOutput | null {
  const kind = message.kind;
  if (kind.type === "toolCall") return kind.output;
  if (kind.type === "toolResult") return kind.output;
  return null;
}

/**
 * Where each occurrence of `needle`, lower case, starts in `text`, ignoring
 * case: one after another, none overlapping the one before, and none for an
 * empty needle.
 */
export function matchStarts(text: string, needle: string): number[] {
  const starts: number[] = [];
  if (!needle) return starts;
  const haystack = text.toLowerCase();
  for (
    let at = haystack.indexOf(needle);
    at >= 0;
    at = haystack.indexOf(needle, at + needle.length)
  ) {
    starts.push(at);
  }
  return starts;
}

/** How often `needle`, lower case, occurs in `text`, ignoring case. */
export function occurrences(text: string, needle: string): number {
  return matchStarts(text, needle).length;
}

/**
 * The text of each part of `message` that its transcript shows, in the order
 * it shows them, as the core searches them.
 */
export function searchable(
  message: Message,
): { part: FindPart; texts: string[] }[] {
  const kind = message.kind;
  switch (kind.type) {
    case "text":
      return [{ part: "text", texts: [kind.text] }];
    case "thinking":
      return [{ part: "thinking", texts: [kind.text] }];
    case "toolCall": {
      const input = callInput(kind);
      const parts: { part: FindPart; texts: string[] }[] = [
        input.part === "diff"
          ? {
              part: "diff",
              texts: input.edits.flatMap((edit) =>
                edit.hunks.flatMap((hunk) =>
                  hunk.lines.map((line) => line.text),
                ),
              ),
            }
          : { part: input.part, texts: [input.text] },
      ];
      if (kind.output)
        parts.push({ part: "output", texts: [kind.output.text] });
      return parts;
    }
    case "toolResult":
      return [{ part: "output", texts: [kind.output.text] }];
    case "marker":
      if (!kind.text) return [];
      return [
        {
          part: kind.kind === "compaction" ? "summary" : "text",
          texts: [kind.text],
        },
      ];
    case "unrecognised":
      return [{ part: "raw", texts: [kind.raw] }];
  }
}
