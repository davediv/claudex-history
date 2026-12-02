import { type KeyboardEvent, type RefObject, useEffect, useState } from "react";

import { useBackend } from "../bridge";
import { isShortcut, shortcutKey, UP_DOWN } from "../shortcuts/registry";
import { IconButton } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { ContextMenu } from "../ui/ContextMenu";
import { FilterIcon, SearchIcon } from "../ui/icons";
import { useMenuButton } from "../ui/menu";
import { wrap } from "../ui/range";
import {
  chipText,
  completeOperator,
  extractChips,
  type FilterChip,
  isSuggested,
  OPERATOR_KINDS,
  OPERATORS,
  pendingOperator,
} from "./operators";
import "./search.css";

type SearchBarProps = {
  field: RefObject<HTMLInputElement | null>;
  text: string;
  onTextChange: (text: string) => void;
  chips: readonly FilterChip[];
  onChipsChange: (chips: FilterChip[]) => void;
  /**
   * The field's other keys, such as those that move through and open the
   * hits and clear the search.
   */
  onKeyDown: (event: KeyboardEvent<HTMLInputElement>) => void;
  /** The results the field controls, and the hit the arrows reached. */
  controls?: string;
  activeDescendant?: string;
  /**
   * The shortcuts that reach the field, for its aria-keyshortcuts, where a
   * window binds any.
   */
  keyShortcuts?: string;
};

/**
 * The search field (US-14, US-17): the chips that narrow it before the
 * text, a menu to add one, and the typed operators that become one, with
 * their values suggested from the index while they are typed.
 */
export function SearchBar({
  field,
  text,
  onTextChange,
  chips,
  onChipsChange,
  onKeyDown,
  controls,
  activeDescendant,
  keyShortcuts,
}: SearchBarProps) {
  const backend = useBackend();
  const [error, setError] = useState<string | null>(null);
  // The menu of filters to add, which its button opens.
  const {
    menu,
    toggle: toggleMenu,
    close: closeMenu,
    opener: addFilter,
  } = useMenuButton();
  const [suggested, setSuggested] = useState<{
    for: string;
    values: string[];
  } | null>(null);
  const [activeSuggestion, setActiveSuggestion] = useState(0);

  // Values for the operator being typed, from the index (US-17).
  const pending = pendingOperator(text);
  const asking = pending ? `${pending.kind}:${pending.value}` : "";
  useEffect(() => {
    if (!pending) return;
    let live = true;
    const answer = (values: string[]) => {
      if (live) setSuggested({ for: asking, values });
    };
    const fixed = OPERATORS[pending.kind].values;
    if (fixed) {
      answer(
        fixed.filter((name) => name.startsWith(pending.value.toLowerCase())),
      );
    } else if (isSuggested(pending.kind)) {
      backend
        .chipValues(pending.kind, pending.value)
        .then(answer, () => answer([]));
    }
    return () => {
      live = false;
    };
    // `pending` is described by `asking`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [backend, asking]);
  const suggestions =
    pending && suggested?.for === asking ? suggested.values : [];

  /** Takes `value` in, turning each finished operator into a chip. */
  function take(value: string, finish = false) {
    const extracted = extractChips(value, finish);
    setError(extracted.error);
    setActiveSuggestion(0);
    if (extracted.chips.length > 0) {
      onChipsChange([...chips, ...extracted.chips]);
    }
    onTextChange(extracted.text);
    return extracted.chips.length > 0;
  }

  function choose(value: string) {
    if (!pending) return;
    take(completeOperator(text, pending.kind, value));
    field.current?.focus();
  }

  function onFieldKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    if (suggestions.length > 0) {
      const move = shortcutKey("searchMove", event);
      if (move) {
        event.preventDefault();
        setActiveSuggestion((at) =>
          wrap(at, UP_DOWN[move], suggestions.length),
        );
        return;
      }
      if (isShortcut("searchOpen", event) || isShortcut("searchTake", event)) {
        event.preventDefault();
        choose(suggestions[activeSuggestion] ?? suggestions[0]);
        return;
      }
    }
    // The registry's `searchOpen` key finishes an operator still being typed.
    if (isShortcut("searchOpen", event) && pending && take(text, true)) {
      event.preventDefault();
      return;
    }
    // The registry's `searchChipOff` key, at the start of the field, takes
    // the last chip off.
    if (
      isShortcut("searchChipOff", event) &&
      input.selectionStart === 0 &&
      input.selectionEnd === 0 &&
      chips.length > 0
    ) {
      event.preventDefault();
      onChipsChange(chips.slice(0, -1));
      return;
    }
    if (isShortcut("searchClear", event)) setError(null);
    onKeyDown(event);
  }

  return (
    <div className="search-bar">
      <label className="search-bar__field">
        <SearchIcon />
        {chips.map((chip, at) => (
          <Chip
            key={`${at}:${chipText(chip)}`}
            className="search-chip"
            onRemove={() => {
              onChipsChange(chips.filter((_, index) => index !== at));
              field.current?.focus();
            }}
          >
            {chipText(chip)}
          </Chip>
        ))}
        <input
          ref={field}
          type="search"
          // Named on its own: the chips beside it are not its name.
          aria-label="Search"
          placeholder={
            chips.length > 0
              ? "Search these sessions…"
              : "Search across everything…"
          }
          aria-keyshortcuts={keyShortcuts}
          aria-controls={controls}
          aria-activedescendant={activeDescendant}
          aria-invalid={error !== null}
          aria-describedby={error ? "search-error" : undefined}
          value={text}
          onChange={(event) => take(event.target.value)}
          onKeyDown={onFieldKeyDown}
        />
      </label>
      <IconButton
        ref={addFilter}
        label="Add a filter"
        icon={<FilterIcon />}
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        // A second press closes the menu it opened.
        onClick={toggleMenu}
      />
      {error && (
        <p id="search-error" className="search-bar__error" role="alert">
          {error}
        </p>
      )}
      {suggestions.length > 0 && (
        <ul
          className="search-bar__suggestions"
          role="listbox"
          aria-label="Suggestions"
        >
          {suggestions.map((value, at) => (
            <li
              key={value}
              role="option"
              aria-selected={at === activeSuggestion}
              className="search-bar__suggestion"
              onMouseDown={(event) => {
                // Keeps the field focused.
                event.preventDefault();
                choose(value);
              }}
            >
              {pending?.kind}:{value}
            </li>
          ))}
        </ul>
      )}
      {menu && (
        <ContextMenu
          at={menu}
          label="Add a filter"
          items={OPERATOR_KINDS.map((kind) => ({
            label: OPERATORS[kind].label,
            onSelect: () => {
              field.current?.focus();
              // An operator of one value, such as Starred, is a chip at once.
              const only =
                OPERATORS[kind].single && OPERATORS[kind].values?.[0];
              if (only) {
                if (!chips.some((chip) => chip.kind === kind)) {
                  onChipsChange([...chips, { kind, value: only }]);
                }
                return;
              }
              const spaced =
                text === "" || /\s$/.test(text) ? text : `${text} `;
              onTextChange(`${spaced}${kind}:`);
            },
          }))}
          onClose={closeMenu}
          opener={addFilter}
        />
      )}
    </div>
  );
}
