import { useContext } from "react";

import type { FindPart } from "../bridge/generated/FindPart";
import { HitsContext, splitAtMatches } from "./find";

type MarkedProps = {
  text: string;
  /** The part of its message the text is. */
  part: FindPart;
  /** How many matches in the part come before this text. */
  offset?: number;
};

/**
 * Text with every match of the find bar marked, and the current match
 * marked apart (US-13).
 */
export function Marked({ text, part, offset = 0 }: MarkedProps) {
  const { needle, active } = useContext(HitsContext);
  if (!needle) return text;
  return splitAtMatches(text, needle).map((piece, at) => {
    if (!piece.match) return piece.text;
    const current = active?.part === part && active.nth === offset + piece.nth;
    return (
      <mark
        key={at}
        className={current ? "find-hit find-hit--active" : "find-hit"}
        data-find-active={current || undefined}
      >
        {piece.text}
      </mark>
    );
  });
}
