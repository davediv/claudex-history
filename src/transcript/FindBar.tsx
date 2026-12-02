import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

import { isShortcut } from "../shortcuts/registry";
import { IconButton } from "../ui/Button";
import { ChevronDownIcon, ChevronUpIcon, CloseIcon } from "../ui/icons";
import { useReturnFocus } from "../ui/modal";

type FindBarProps = {
  query: string;
  onQueryChange: (query: string) => void;
  /** The current match, from 0, once there are matches. */
  current: number;
  /** How many matches there are; null while they are being found. */
  total: number | null;
  /** Why finding failed, when it did. */
  failed: string | null;
  /** Steps to the next match, or back to the previous one. */
  onStep: (direction: 1 | -1) => void;
  onClose: () => void;
  /** Changes each time the bar is asked for, so it takes focus again. */
  focusRequest: number;
  /** Where the focus goes as it closes when where it came from is gone. */
  focusFallback: RefObject<HTMLElement | null>;
};

/**
 * The bar the registry's `find` shortcut opens over a transcript (US-13):
 * what to find, which match of how many, and the steps between them. Its
 * `findNext` and `findPrevious` keys step forward and back, and `findClose`
 * closes it, giving the focus back to where it was.
 */
export function FindBar({
  query,
  onQueryChange,
  current,
  total,
  failed,
  onStep,
  onClose,
  focusRequest,
  focusFallback,
}: FindBarProps) {
  const bar = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  useReturnFocus(bar, focusFallback, focusRequest);

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, [focusRequest]);

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (isShortcut("findNext", event)) {
      event.preventDefault();
      onStep(1);
    } else if (isShortcut("findPrevious", event)) {
      event.preventDefault();
      onStep(-1);
    } else if (isShortcut("findClose", event)) {
      event.preventDefault();
      onClose();
    }
  }

  const count = !query
    ? ""
    : failed !== null
      ? "Find failed"
      : total === null
        ? "Finding…"
        : total === 0
          ? "No matches"
          : `${current + 1} of ${total}`;
  return (
    <div
      ref={bar}
      className="find-bar"
      role="search"
      aria-label="Find in transcript"
    >
      <input
        ref={input}
        type="search"
        className="find-bar__input"
        aria-label="Find in transcript"
        placeholder="Find in transcript"
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        onKeyDown={onKeyDown}
      />
      <span
        className="find-bar__count"
        role="status"
        title={failed ?? undefined}
      >
        {count}
      </span>
      <IconButton
        label="Previous match"
        icon={<ChevronUpIcon />}
        disabled={!total}
        onClick={() => onStep(-1)}
      />
      <IconButton
        label="Next match"
        icon={<ChevronDownIcon />}
        disabled={!total}
        onClick={() => onStep(1)}
      />
      <IconButton label="Close find" icon={<CloseIcon />} onClick={onClose} />
    </div>
  );
}
