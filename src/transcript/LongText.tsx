import { useEffect, useMemo, useState } from "react";

/** How much text is added to the page at a time. */
const CHUNK = 64 * 1024;

/**
 * Text that may be megabytes long, such as a tool's whole output, shown a
 * piece at a time with a pause between pieces, so the interface keeps
 * answering while it fills in.
 */
export function LongText({ text }: { text: string }) {
  const chunks = useMemo(() => {
    const pieces = [];
    for (let at = 0; at < text.length; at += CHUNK) {
      pieces.push(text.slice(at, at + CHUNK));
    }
    return pieces;
  }, [text]);
  const [shown, setShown] = useState(1);

  useEffect(() => {
    if (shown >= chunks.length) return;
    const next = setTimeout(() => setShown((count) => count + 1), 0);
    return () => clearTimeout(next);
  }, [shown, chunks.length]);

  return (
    <pre className="tool-detail__text" aria-busy={shown < chunks.length}>
      {chunks.slice(0, shown).map((chunk, at) => (
        <span key={at}>{chunk}</span>
      ))}
    </pre>
  );
}
