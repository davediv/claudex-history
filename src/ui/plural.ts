/** `count` with `word`, plural when it is not one: "1 session", "3 sessions". */
export function plural(count: number, word: string): string {
  return `${count.toLocaleString("en-US")} ${word}${count === 1 ? "" : "s"}`;
}
