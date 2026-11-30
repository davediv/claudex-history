// A rehype plugin that marks each match of the find bar in Markdown, the
// current one apart, as `Marked` does for plain text (US-13).

import { splitAtMatches } from "./find";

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

/** Wraps every match of `needle` in the tree's text in a `mark`. */
export function rehypeMark({ needle, active }: Options) {
  return (tree: Node) => {
    let nth = 0;
    const visit = (node: Node) => {
      if (!node.children) return;
      node.children = node.children.flatMap((child): Node[] => {
        if (child.type !== "text" || !child.value) {
          visit(child);
          return [child];
        }
        return splitAtMatches(child.value, needle).map((piece) => {
          if (!piece.match) return { type: "text", value: piece.text };
          const current = nth === active;
          nth += 1;
          return {
            type: "element",
            tagName: "mark",
            properties: {
              className: current
                ? ["find-hit", "find-hit--active"]
                : ["find-hit"],
              ...(current ? { dataFindActive: true } : {}),
            },
            children: [{ type: "text", value: piece.text }],
          };
        });
      });
    };
    visit(tree);
  };
}
