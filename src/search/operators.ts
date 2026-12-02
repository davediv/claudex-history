// Typed operators and the filter chips they become (US-17, D-59, D-91). One
// parser serves the main window's search field and the quick-search panel,
// so both read the same input the same way.

import type { ChipFilters } from "../bridge/generated/ChipFilters";
import type { SuggestKind } from "../bridge/generated/SuggestKind";
import { tagName } from "../tags/names";

/** What a chip narrows by. */
export type ChipKind =
  "source" | "project" | "branch" | "model" | "tag" | "is" | "before" | "after";

/** One filter: what it narrows by, and the value it holds. */
export type FilterChip = { kind: ChipKind; value: string };

/** What the search field knows of an operator. */
type Operator = {
  /** What its entry in the filter menu is called. */
  label: string;
  /** The values it suggests while typed, when they are a fixed few. */
  values?: readonly string[];
  /** Whether the index suggests its values while it is typed. */
  suggested?: boolean;
  /** Whether it has one value only, so the menu adds it as a chip at once. */
  single?: boolean;
};

/** Every operator, in the order the filter menu offers them. */
export const OPERATORS: Readonly<Record<ChipKind, Operator>> = {
  // One name per source; the others it takes are not suggested.
  source: { label: "Source", values: ["claude", "codex"] },
  project: { label: "Project", suggested: true },
  branch: { label: "Branch", suggested: true },
  model: { label: "Model", suggested: true },
  tag: { label: "Tag", suggested: true },
  // Only that a session is starred (US-33).
  is: { label: "Starred", values: ["starred"], single: true },
  before: { label: "Before a date" },
  after: { label: "After a date" },
};

/** Every operator's kind, in the filter menu's order. */
export const OPERATOR_KINDS = Object.keys(OPERATORS) as ChipKind[];

/**
 * Every operator as it is typed, in the filter menu's order: its name, and
 * for one of a single value that value too ("is:starred").
 */
export const OPERATOR_NAMES: readonly string[] = OPERATOR_KINDS.map((kind) => {
  const only = OPERATORS[kind].single && OPERATORS[kind].values?.[0];
  return only ? `${kind}:${only}` : `${kind}:`;
});

/** The chips whose values the index suggests while they are typed. */
export function isSuggested(kind: ChipKind): kind is SuggestKind {
  return OPERATORS[kind].suggested === true;
}

/** The sources an operator may name, by every name it accepts. */
const SOURCES: Record<string, string> = {
  claude: "claudeCode",
  claudecode: "claudeCode",
  "claude-code": "claudeCode",
  "claude code": "claudeCode",
  cc: "claudeCode",
  codex: "codex",
  cx: "codex",
};

/** The search, the chips the input's operators became, and any error. */
export type Extracted = {
  /** The input with each operator that became a chip taken out. */
  text: string;
  chips: FilterChip[];
  /** Why an operator could not become a chip, such as a date that is not one. */
  error: string | null;
};

/** One whitespace-separated token of the input, quotes kept together. */
type Token = { text: string; start: number; end: number; closed: boolean };

/** The tokens of `input`, a quoted run inside one kept whole. */
function tokens(input: string): Token[] {
  const found: Token[] = [];
  let at = 0;
  while (at < input.length) {
    while (at < input.length && /\s/.test(input[at])) at += 1;
    if (at >= input.length) break;
    const start = at;
    let quoted = false;
    while (at < input.length && (quoted || !/\s/.test(input[at]))) {
      if (input[at] === '"') quoted = !quoted;
      at += 1;
    }
    found.push({
      text: input.slice(start, at),
      start,
      end: at,
      closed: !quoted,
    });
  }
  return found;
}

/** `value` without the quotes around it, if it has them. */
function unquote(value: string): string {
  return value.length >= 2 && value.startsWith('"') && value.endsWith('"')
    ? value.slice(1, -1)
    : value;
}

/** The operator a token starts with, and what follows its colon. */
function operatorName(token: string): { kind: ChipKind; rest: string } | null {
  const colon = token.indexOf(":");
  if (colon <= 0) return null;
  const name = token.slice(0, colon).toLowerCase();
  if (!(OPERATOR_KINDS as readonly string[]).includes(name)) return null;
  return { kind: name as ChipKind, rest: token.slice(colon + 1) };
}

/** The operator a token starts with, and its value, when it is one. */
function operatorOf(token: string): { kind: ChipKind; value: string } | null {
  const operator = operatorName(token);
  return operator && { kind: operator.kind, value: unquote(operator.rest) };
}

/** Whether `value` names a real year, month or day: 2026, 2026-10 or 2026-10-15. */
function isDate(value: string): boolean {
  const match = /^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$/.exec(value);
  if (!match) return false;
  const [, , month, day] = match;
  if (month && (Number(month) < 1 || Number(month) > 12)) return false;
  if (day) {
    const date = new Date(`${value}T00:00:00Z`);
    return (
      !Number.isNaN(date.getTime()) && date.toISOString().startsWith(value)
    );
  }
  return true;
}

/**
 * The chip `kind` with `value`, normalised; or why it cannot be one, such as
 * a date that is not a date or a source that is not one.
 */
export function makeChip(
  kind: ChipKind,
  value: string,
): FilterChip | { error: string } {
  const trimmed = value.trim();
  switch (kind) {
    case "source": {
      const source = SOURCES[trimmed.toLowerCase()];
      return source
        ? { kind, value: source }
        : {
            error: `“${trimmed}” is not a source. Use ${OPERATORS.source.values?.join(" or ")}.`,
          };
    }
    case "is":
      return OPERATORS.is.values?.includes(trimmed.toLowerCase())
        ? { kind, value: trimmed.toLowerCase() }
        : {
            error: `“${trimmed}” is not something to filter by. Use is:starred.`,
          };
    case "tag": {
      // A tag's spaces are one each, as the core keeps it.
      const tag = tagName(trimmed);
      return tag ? { kind, value: tag } : { error: "A filter needs a value." };
    }
    case "before":
    case "after":
      return isDate(trimmed)
        ? { kind, value: trimmed }
        : {
            error: `“${trimmed}” is not a date. Use a year, a month or a day: 2026, 2026-10 or 2026-10-15.`,
          };
    default:
      return trimmed
        ? { kind, value: trimmed }
        : { error: "A filter needs a value." };
  }
}

/**
 * Turns each finished operator in `input` — `source:`, `project:`,
 * `branch:`, `model:`, `tag:`, `is:starred`, `before:` or `after:` with a
 * value, a value with spaces in quotes — into a chip. An operator is
 * finished once whitespace follows it, or when `finish` says the input is
 * complete, as the search field's `searchOpen` key does. An unknown
 * operator stays search text; one whose value
 * is not valid stays too, with the reason in `error`.
 */
export function extractChips(input: string, finish = false): Extracted {
  const chips: FilterChip[] = [];
  let error: string | null = null;
  let text = "";
  let from = 0;
  for (const token of tokens(input)) {
    const finished = token.closed && (finish || token.end < input.length);
    const operator = finished ? operatorOf(token.text) : null;
    if (!operator || operator.value === "") continue;
    const chip = makeChip(operator.kind, operator.value);
    if ("error" in chip) {
      error = chip.error;
      continue;
    }
    chips.push(chip);
    text += input.slice(from, token.start);
    // The space after the operator goes with it.
    from = Math.min(input.length, token.end + 1);
  }
  text += input.slice(from);
  return {
    text: text.replace(/\s{2,}/g, " ").replace(/^\s+/, ""),
    chips,
    error,
  };
}

/** The operator being typed at the end of `input`, and where it starts. */
function pending(
  input: string,
): { kind: ChipKind; value: string; start: number } | null {
  const last = tokens(input).at(-1);
  if (!last || last.end < input.length) return null;
  const operator = operatorName(last.text);
  return (
    operator && {
      kind: operator.kind,
      value: operator.rest.replace(/^"/, ""),
      start: last.start,
    }
  );
}

/** The operator being typed at the end of `input`, for suggestions. */
export function pendingOperator(
  input: string,
): { kind: ChipKind; value: string } | null {
  const operator = pending(input);
  return operator && { kind: operator.kind, value: operator.value };
}

/**
 * `input` without an operator still being typed at its end: that is a chip
 * in the making, not search text.
 */
export function searchText(input: string): string {
  const operator = pending(input);
  return operator ? input.slice(0, operator.start) : input;
}

/** `input` with its last token replaced by the chip `kind` with `value`. */
export function completeOperator(
  input: string,
  kind: ChipKind,
  value: string,
): string {
  const last = tokens(input).at(-1);
  const head = last ? input.slice(0, last.start) : input;
  return `${head}${chipText({ kind, value })} `;
}

/** A chip as it would be typed: `project:"my app"`. */
export function chipText({ kind, value }: FilterChip): string {
  return /\s/.test(value) ? `${kind}:"${value}"` : `${kind}:${value}`;
}

/** What narrows a list or a search, as its empty state says it. */
export function filteredBy(chips: readonly FilterChip[]): string {
  return `Filtered by ${chips.map(chipText).join(", ")}.`;
}

/** The first moment of the period a date names, and of the one after it. */
export function dateBounds(value: string): { start: Date; end: Date } {
  const [year, month, day] = value.split("-").map(Number);
  if (day) {
    const start = new Date(Date.UTC(year, month - 1, day));
    return { start, end: new Date(Date.UTC(year, month - 1, day + 1)) };
  }
  if (month) {
    return {
      start: new Date(Date.UTC(year, month - 1, 1)),
      end: new Date(Date.UTC(year, month, 1)),
    };
  }
  return {
    start: new Date(Date.UTC(year, 0, 1)),
    end: new Date(Date.UTC(year + 1, 0, 1)),
  };
}

/**
 * `chips` as the core's filters, all of which must hold: active before the
 * earliest `before:` chip's start, and from the latest `after:` chip's
 * period's end.
 */
export function toFilters(chips: readonly FilterChip[]): ChipFilters {
  const of = (kind: ChipKind) =>
    chips.filter((chip) => chip.kind === kind).map((chip) => chip.value);
  const before = of("before").map((value) => dateBounds(value).start);
  const after = of("after").map((value) => dateBounds(value).end);
  const earliest = before.sort((a, b) => a.getTime() - b.getTime())[0];
  const latest = after.sort((a, b) => b.getTime() - a.getTime())[0];
  return {
    sources: of("source"),
    projects: of("project"),
    branches: of("branch"),
    models: of("model"),
    before: earliest ? earliest.toISOString() : null,
    after: latest ? latest.toISOString() : null,
    starred: of("is").includes("starred"),
    tags: of("tag"),
  };
}
