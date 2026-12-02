import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

import { isShortcut, shortcutKey } from "../shortcuts/registry";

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
 * Puts the focus back where it was as something that takes it, such as a
 * dialog or the find bar, goes away: or on `fallback` when that place is
 * gone. Where it was is noted as it opens and each time `request` changes,
 * unless the focus is already within `within`; called before the effect
 * that moves the focus in, it notes it first. Focus that has already gone
 * elsewhere as it goes away, such as to another session's row while the
 * find bar of the one before goes with its transcript, stays there: only
 * focus lost with it is put back.
 */
export function useReturnFocus(
  within: RefObject<HTMLElement | null>,
  fallback?: RefObject<HTMLElement | null>,
  request?: unknown,
) {
  const returnTo = useRef<Element | null>(null);
  useEffect(() => {
    const from = document.activeElement;
    if (!within.current?.contains(from)) returnTo.current = from;
  }, [within, request]);
  useEffect(
    () => () => {
      const now = document.activeElement;
      if (now && now !== document.body && now.isConnected) return;
      const back = returnTo.current;
      const there =
        back instanceof HTMLElement &&
        back.isConnected &&
        back !== document.body;
      (there ? back : fallback?.current)?.focus();
    },
    [fallback],
  );
}

/**
 * Makes the element `modal` holds behave as a modal: focus moves into it on
 * opening (to `initial`, or its first stop) and back to where it was on
 * closing, the registry's `nextControl` keys go round its controls only,
 * its `close` shortcut calls `onClose`, and no key reaches what is behind
 * it. Returns its key handler.
 */
export function useModal(
  modal: RefObject<HTMLElement | null>,
  onClose: () => void,
  initial?: RefObject<HTMLElement | null>,
): (event: KeyboardEvent<HTMLElement>) => void {
  useReturnFocus(modal);
  useEffect(() => {
    const root = modal.current;
    if (root) (initial?.current ?? tabbable(root)[0] ?? root).focus();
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
    const tab = shortcutKey("nextControl", event);
    if (!tab || !root) return;
    const stops = tabbable(root);
    const first = stops[0];
    const last = stops[stops.length - 1];
    if (!first || !last) return;
    if (tab === "Shift+Tab" && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (tab === "Tab" && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  };
}
