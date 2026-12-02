import type { SnippetPiece } from "../bridge/generated/SnippetPiece";

/**
 * A hit's snippet: its text, the words the query matched marked, each mark
 * of `className`.
 */
export function Snippet({
  pieces,
  className,
}: {
  pieces: readonly SnippetPiece[];
  className: string;
}) {
  return pieces.map((piece, at) =>
    piece.matched ? (
      <mark key={at} className={className}>
        {piece.text}
      </mark>
    ) : (
      <span key={at}>{piece.text}</span>
    ),
  );
}
