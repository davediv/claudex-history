import type { Progress } from "../bridge/generated/Progress";

/**
 * How far `progress` has got, from 0 to 1, as ProgressIndicator takes it:
 * undefined while its total is unknown.
 */
export function fractionDone(
  progress: Pick<Progress, "done" | "total"> | null | undefined,
): number | undefined {
  return progress?.total ? progress.done / progress.total : undefined;
}
