import type { SearchKind } from "../bridge/generated/SearchKind";
import { knownSource } from "../ui/sources";

/** Who said a hit's words, or what part of the work they are. */
export function kindLabel(kind: SearchKind, source: string): string {
  switch (kind) {
    case "person":
      return "You";
    case "agent":
      return knownSource(source)?.agent ?? "Agent";
    case "thinking":
      return "Thinking";
    case "toolInput":
      return "Tool input";
    case "toolOutput":
      return "Tool output";
    case "context":
      return "Context";
  }
}
