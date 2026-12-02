// The little of a hast tree the transcript's rehype plugins read and write.

/** A node of the tree: an element, or text. */
export type Node = {
  type: string;
  value?: string;
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: Node[];
};

/**
 * The blocks of text in Markdown: paragraphs, list items, headings, table
 * cells, definitions and quotes.
 */
export const TEXT_BLOCKS = [
  "p",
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
];
