/** One of a few choices, as a segmented control offers them. */
export type Choice<T extends string> = { value: T; label: string };

/** What `options` call the choice `value`, or `value` when none is it. */
export function labelOf<T extends string>(
  options: readonly Choice<T>[],
  value: T,
): string {
  return options.find((option) => option.value === value)?.label ?? value;
}
