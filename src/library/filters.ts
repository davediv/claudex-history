import type { SessionFilter } from "../bridge/generated/SessionFilter";

/** The library filter's choices, in order (D-19). */
export const FILTERS = [
  { value: "mine", label: "Mine" },
  { value: "headless", label: "Headless runs" },
  { value: "everything", label: "Everything" },
] as const satisfies readonly { value: SessionFilter; label: string }[];
