// The interface's stylesheets as text, and their rules, for tests that read
// the CSS itself: what the tokens define, and what Reduce Motion stills.

/** Every stylesheet under src, by its path from here, such as `../ui/tokens.css`. */
export const SHEETS: [path: string, css: string][] = Object.entries(
  import.meta.glob<string>("../**/*.css", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
);

/** The stylesheet at `path` under src, such as `ui/tokens.css`. */
export function sheet(path: string): string {
  const found = SHEETS.find(([at]) => at === `../${path}`);
  if (!found) throw new Error(`No stylesheet ${path}`);
  return found[1];
}

/** The rules of `css` that hold no other, each as its selector and body. */
export function rules(css: string): [selector: string, body: string][] {
  return [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(
    ([, selector, body]) => [selector, body],
  );
}
