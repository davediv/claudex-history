import { type KeyboardEvent, useRef } from "react";

import { type KeysOf, shortcutKey, UP_DOWN } from "../shortcuts/registry";
import type { Choice } from "./choices";
import { wrap } from "./range";

type SegmentedProps<T extends string> = {
  /** What the choice is about, read out for the group. */
  label: string;
  options: readonly Choice<T>[];
  value: T;
  onChange: (value: T) => void;
};

/** Which way each of the registry's choice keys moves: back or on. */
const STEP: Record<KeysOf<"choose">, 1 | -1> = {
  ...UP_DOWN,
  ArrowLeft: -1,
  ArrowRight: 1,
};

/**
 * A choice of one among a few, shown side by side: a radio group, so it is
 * one Tab stop whose arrow keys move the choice.
 */
export function Segmented<T extends string>({
  label,
  options,
  value,
  onChange,
}: SegmentedProps<T>) {
  const group = useRef<HTMLDivElement>(null);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const key = shortcutKey("choose", event);
    if (!key) return;
    event.preventDefault();
    const at = options.findIndex((option) => option.value === value);
    const next = wrap(at, STEP[key], options.length);
    onChange(options[next].value);
    const radios = group.current?.querySelectorAll<HTMLElement>("[role=radio]");
    radios?.[next]?.focus();
  }

  return (
    <div
      ref={group}
      className="segmented"
      role="radiogroup"
      aria-label={label}
      onKeyDown={onKeyDown}
    >
      {options.map((option) => {
        const checked = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            className="segmented__option"
            aria-checked={checked}
            tabIndex={checked ? 0 : -1}
            onClick={() => onChange(option.value)}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
