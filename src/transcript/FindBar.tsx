import { type KeyboardEvent, useEffect, useRef } from "react";

import { isShortcut } from "../shortcuts/registry";
import { IconButton } from "../ui/Button";
import { ChevronDownIcon, ChevronUpIcon, CloseIcon } from "../ui/icons";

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
};

/**
 * The bar Cmd+F opens over a transcript (US-13): what to find, which match
 * of how many, and the steps between them. Enter steps forward, Shift+Enter
 * back, and Esc closes it.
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
}: FindBarProps) {
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, [focusRequest]);

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (isShortcut("findNext", event) || isShortcut("findPrevious", event)) {
      event.preventDefault();
      onStep(event.shiftKey ? -1 : 1);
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
    <div className="find-bar" role="search" aria-label="Find in transcript">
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
