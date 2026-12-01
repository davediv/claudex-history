// How a tag is named (US-34, D-84), as the core's `TagName` names it: free
// form, trimmed, each run of spaces made one, and told apart from another
// case aside.

/** The most characters a tag's name holds, as the core's. */
export const TAG_MAX_CHARS = 64;

/** `raw` as a tag's name: trimmed, each run of spaces made one. */
export function tagName(raw: string): string {
  return raw.trim().split(/\s+/).join(" ");
}

/** What a tag is told apart by: its name, case aside. */
export function tagKey(name: string): string {
  return name.toLowerCase();
}

/** Whether `a` and `b` name the same tag, case aside. */
export function sameTag(a: string, b: string): boolean {
  return tagKey(a) === tagKey(b);
}
