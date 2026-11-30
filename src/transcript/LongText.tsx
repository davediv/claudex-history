import { memo, useContext, useEffect, useMemo, useState } from "react";

import type { FindPart } from "../bridge/generated/FindPart";
import { occurrences } from "../bridge/messages";
import { HitsContext } from "./find";
import { Marked } from "./Marked";

/** How much text is added to the page at a time. */
const CHUNK = 64 * 1024;

type LongTextProps = {
  text: string;
  /** The part of its message the text is, for find's marks. */
  part: FindPart;
};

/**
 * Text that may be megabytes long, such as a tool's whole output, shown a
 * piece at a time with a pause between pieces, so the interface keeps
 * answering while it fills in.
 */
export function LongText({ text, part }: LongTextProps) {
  const { needle } = useContext(HitsContext);
  const chunks = useMemo(() => pieces(text, needle), [text, needle]);
  // How many of find's matches come before each piece, counted once.
  const offsets = useMemo(
    () => matchesBefore(chunks, needle),
    [chunks, needle],
  );
  const [shown, setShown] = useState(1);

  useEffect(() => {
    if (shown >= chunks.length) return;
    const next = setTimeout(() => setShown((count) => count + 1), 0);
    return () => clearTimeout(next);
  }, [shown, chunks.length]);

  return (
    <pre className="tool-detail__text" aria-busy={shown < chunks.length}>
      {chunks.slice(0, shown).map((chunk, at) => (
        <Piece key={at} text={chunk} part={part} offset={offsets[at]} />
      ))}
    </pre>
  );
}

/** One piece of a long text, rendered again only when its marks change. */
const Piece = memo(function Piece(props: {
  text: string;
  part: FindPart;
  offset: number;
}) {
  return (
    <span>
      <Marked {...props} />
    </span>
  );
});

/**
 * `text` in pieces of about [`CHUNK`] characters, none of them cutting a
 * match of `needle` in two, so each piece is marked on its own.
 */
function pieces(text: string, needle: string): string[] {
  const lower = needle ? text.toLowerCase() : "";
  const found = [];
  for (let at = 0; at < text.length;) {
    let end = Math.min(at + CHUNK, text.length);
    if (needle && end < text.length) {
      // A match that starts before the cut and ends after it moves the cut.
      const straddling = lower.indexOf(needle, end - needle.length + 1);
      if (straddling >= 0 && straddling < end) end = straddling + needle.length;
    }
    found.push(text.slice(at, end));
    at = end;
  }
  return found;
}

/** How many matches of `needle` come before each of `chunks`. */
function matchesBefore(chunks: readonly string[], needle: string): number[] {
  let matches = 0;
  return chunks.map((chunk) => {
    const before = matches;
    matches += occurrences(chunk, needle);
    return before;
  });
}
