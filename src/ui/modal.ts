import { type KeyboardEvent, type RefObject, useEffect } from "react";

import { isShortcut } from "../shortcuts/registry";

/** Every element in `root` that Tab can reach, in order. */
function tabbable(root: HTMLElement): HTMLElement[] {
  return [
    ...root.querySelectorAll<HTMLElement>(
      'button, input, select, textarea, a[href], [tabindex]:not([tabindex="-1"])',
    ),
  ].filter(
    (element) =>
      element.tabIndex >= 0 && !element.matches(":disabled, [hidden] *"),
  );
}

/**
 * Makes the element `modal` holds behave as a modal: focus moves into it on
 * opening (to `initial`, or its first stop) and back to where it was on
 * closing, Tab stays within it, Esc calls `onClose`, and no key reaches what
 * is behind it. Returns its key handler.
 */
export function useModal(
  modal: RefObject<HTMLElement | null>,
  onClose: () => void,
  initial?: RefObject<HTMLElement | null>,
): (event: KeyboardEvent<HTMLElement>) => void {
  useEffect(() => {
    const returnTo = document.activeElement;
    const root = modal.current;
    if (root) (initial?.current ?? tabbable(root)[0] ?? root).focus();
    return () => {
      if (returnTo instanceof HTMLElement && returnTo.isConnected) {
        returnTo.focus();
      }
    };
    // Focus moves in once, as it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (event) => {
    // Nothing behind a modal hears its keys.
    event.stopPropagation();
    if (isShortcut("close", event)) {
      event.preventDefault();
      onClose();
      return;
    }
    const root = modal.current;
    if (event.key !== "Tab" || !root) return;
    const stops = tabbable(root);
    const first = stops[0];
    const last = stops[stops.length - 1];
    if (!first || !last) return;
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  };
}
