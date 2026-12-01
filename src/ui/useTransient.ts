import { useEffect, useState } from "react";

/**
 * A value shown for a while, such as what an action did: `show` sets it,
 * and it clears itself `ms` after it was last shown; `show(null)` clears it
 * at once.
 */
export function useTransient<T>(
  ms: number,
): [T | null, (value: T | null) => void] {
  // Boxed, so showing the same value again starts its time over.
  const [shown, setShown] = useState<{ value: T } | null>(null);
  useEffect(() => {
    if (!shown) return;
    const timer = setTimeout(() => setShown(null), ms);
    return () => clearTimeout(timer);
  }, [shown, ms]);
  return [
    shown && shown.value,
    (value) => setShown(value === null ? null : { value }),
  ];
}
