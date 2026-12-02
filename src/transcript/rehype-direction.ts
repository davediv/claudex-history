// A rehype plugin that lets each block of a message's Markdown take its
// direction from its own words (D-90): a paragraph in Arabic or Hebrew reads
// right to left, aligned to the right, beside one in English, as each
// paragraph's first strong letter decides. Code keeps reading left to right.

/** The little of a hast tree this plugin reads and writes. */
type Node = {
  type: string;
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: Node[];
};

/** The blocks that take their own direction: text, never code. */
const BLOCKS = new Set([
  "p",
  "ul",
  "ol",
  "li",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "td",
  "th",
  "dt",
  "dd",
  "blockquote",
]);

/** Sets `dir="auto"` on every block of text in the tree. */
export function rehypeDirection() {
  const visit = (node: Node) => {
    if (node.type === "element" && BLOCKS.has(node.tagName ?? "")) {
      node.properties = { ...node.properties, dir: "auto" };
    }
    node.children?.forEach(visit);
  };
  return visit;
}
