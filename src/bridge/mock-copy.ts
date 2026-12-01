// What the quick-search panel's Cmd+C copies (US-19), as the core's
// `panel_copy` writes it (src-tauri/src/export/mod.rs) and the mock backend
// serves it: the text of the message a hit is in, from the part the match
// is in, before its secrets are masked.

import type { FindPart } from "./generated/FindPart";
import type { Message } from "./generated/Message";

/** The text of `message` that the part `part` shows. */
export function messageText(message: Message, part: FindPart): string {
  const kind = message.kind;
  switch (kind.type) {
    case "text":
    case "thinking":
      return kind.text;
    case "toolCall":
      if (part === "output") return kind.output?.text ?? "";
      if (part === "command" && kind.command) return kind.command;
      if (part === "diff" && kind.edits.length > 0) {
        return JSON.stringify(kind.edits, null, 2);
      }
      return kind.command ?? JSON.stringify(kind.input, null, 2);
    case "toolResult":
      return kind.output.text;
    default:
      return JSON.stringify(kind, null, 2);
  }
}
