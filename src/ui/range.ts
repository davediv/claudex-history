// Places and values kept within bounds: a menu's or a choice's arrows go
// round past either end, while a list's, a chart's and a pane's stop there.

/**
 * The place `by` steps from `at` in a list of `length` places, going round
 * past either end.
 */
export function wrap(at: number, by: number, length: number): number {
  return (((at + by) % length) + length) % length;
}

/** `value`, or `min` or `max` when it is past one of them. */
export function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}
