// A rehype plugin that marks each match of the find bar in Markdown, the
// current one apart, as `Marked` does for plain text (US-13). A match is
// found across all the text of a block, so one that runs through
// formatting or highlighted code is marked piece by piece.

/** The little of a hast tree this plugin reads and writes. */
type Node = {
  type: string;
  value?: string;
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: Node[];
};

type Options = {
  /** What is being found, lower case. */
  needle: string;
  /** Which match in this text is the current one, or -1. */
  active: number;
};

/** The elements whose text is read as one run: a match never leaves one. */
const BLOCKS = new Set([
  "p",
  "li",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "pre",
  "td",
  "th",
  "dt",
  "dd",
  "blockquote",
]);

/** A run of text nodes read as one, each with the node holding it. */
type Run = { parent: Node; node: Node }[];

/** Wraps every match of `needle` in the tree's text in a `mark`. */
export function rehypeMark({ needle, active }: Options) {
  return (tree: Node) => {
    let nth = 0;
    let run: Run = [];
    const flush = () => {
      if (run.length > 0) nth = markRun(run, needle, active, nth);
      run = [];
    };
    const visit = (node: Node) => {
      // A copy: marking replaces children of nodes already visited.
      for (const child of [...(node.children ?? [])]) {
        // Raw HTML is shown as text (react-markdown's own rule), and found.
        if (child.type === "raw") child.type = "text";
        if (child.type === "text") {
          run.push({ parent: node, node: child });
        } else if (child.type === "element") {
          const block = BLOCKS.has(child.tagName ?? "");
          if (block) flush();
          visit(child);
          if (block) flush();
        }
      }
    };
    visit(tree);
    flush();
  };
}

/**
 * Marks every match of `needle` in `run`'s text, numbering them from `nth`;
 * returns the number after its last.
 */
function markRun(run: Run, needle: string, active: number, nth: number) {
  const text = run.map(({ node }) => node.value ?? "").join("");
  const lower = text.toLowerCase();
  const matches: [number, number][] = [];
  for (
    let at = lower.indexOf(needle);
    at >= 0;
    at = lower.indexOf(needle, at + needle.length)
  ) {
    matches.push([at, at + needle.length]);
  }
  let start = 0;
  for (const { parent, node } of run) {
    const end = start + (node.value?.length ?? 0);
    const pieces: Node[] = [];
    let cursor = start;
    matches.forEach(([from, to], match) => {
      if (to <= start || from >= end) return;
      const pieceFrom = Math.max(from, start);
      const pieceTo = Math.min(to, end);
      if (pieceFrom > cursor) {
        pieces.push({ type: "text", value: text.slice(cursor, pieceFrom) });
      }
      const current = nth + match === active;
      pieces.push({
        type: "element",
        tagName: "mark",
        properties: {
          className: current ? ["find-hit", "find-hit--active"] : ["find-hit"],
          ...(current ? { dataFindActive: true } : {}),
        },
        children: [{ type: "text", value: text.slice(pieceFrom, pieceTo) }],
      });
      cursor = pieceTo;
    });
    if (cursor > start) {
      if (cursor < end) {
        pieces.push({ type: "text", value: text.slice(cursor, end) });
      }
      const children = parent.children ?? [];
      children.splice(children.indexOf(node), 1, ...pieces);
    }
    start = end;
  }
  return nth + matches.length;
}
