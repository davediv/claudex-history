import { type RefObject, useEffect, useRef } from "react";

/**
 * A ref that holds `value` as of the last render, for an effect or callback
 * that calls it without running again each time it changes.
 */
export function useLatest<T>(value: T): RefObject<T> {
  const latest = useRef(value);
  useEffect(() => {
    latest.current = value;
  });
  return latest;
}
