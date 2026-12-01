// The mock backend's copy of the core's secret masking (src-tauri/src/export/
// mask.rs), so `dev:mock` and the interface tests mask what they copy as the
// app does. Both read the same rules, secrets.json; mock-mask.test.ts holds
// this copy to the fixture corpus's planted secrets and look-alikes.

import RULES from "../../src-tauri/src/export/secrets.json";

/** What a masked secret is replaced with. */
export const MASK_PLACEHOLDER = RULES.placeholder;

/** The patterns, compiled once; `g` replaces every match. */
const PATTERNS = RULES.patterns.map(({ pattern, group }) => ({
  regex: new RegExp(pattern, "g"),
  group: group ?? 0,
}));

const NAMES = RULES.assignment;

/** `text` with every likely secret replaced by the placeholder. */
export function mockMask(text: string): string {
  let masked = text;
  for (const { regex, group } of PATTERNS) {
    masked = masked.replace(regex, (whole, ...rest: unknown[]) => {
      if (group === 0) return MASK_PLACEHOLDER;
      const secret = rest[group - 1];
      if (typeof secret !== "string") return whole;
      // The secret's place in the match: the last time it occurs there, as
      // it is the last group of every pattern that names one.
      const start = whole.lastIndexOf(secret);
      return (
        whole.slice(0, start) +
        MASK_PLACEHOLDER +
        whole.slice(start + secret.length)
      );
    });
  }
  return assignments(masked);
}

/**
 * `text` with the values of the assignments that name a secret masked; an
 * assignment that does not is looked into.
 */
function assignments(text: string): string {
  return text.replace(
    new RegExp(NAMES.pattern, "g"),
    (whole, name: string, separator: string, quote: string, value: string) => {
      const before = whole.slice(0, whole.length - value.length);
      const loose = separator === ":" && quote === "";
      return namesSecret(name) && holdsSecret(value, loose)
        ? before + MASK_PLACEHOLDER
        : before + assignments(value);
    },
  );
}

/** Whether `name` is a secret's name, as the core decides. */
function namesSecret(name: string): boolean {
  const all = parts(name);
  const last = all.at(-1);
  if (last === undefined || NAMES.descriptors.includes(last)) return false;
  const word = all.some((part) => NAMES.words.includes(part));
  const pair = all.some(
    (part, at) =>
      at + 1 < all.length &&
      NAMES.pairs.some(
        ([first, second]) => part === first && all[at + 1] === second,
      ),
  );
  const environmentKey =
    all.length > 1 && last === "key" && !/[a-z]/.test(name);
  return word || pair || environmentKey;
}

/** Whether `value` could be a secret rather than a setting or a word. */
function holdsSecret(value: string, loose: boolean): boolean {
  const length = [...value].length;
  return (
    length >= NAMES.minLength &&
    !/^[0-9]+$/.test(value) &&
    !NAMES.ignoredStarts.includes(value[0] ?? "") &&
    !NAMES.ignoredValues.includes(value.toLowerCase()) &&
    (!loose || (length >= NAMES.minLooseLength && /[0-9]/.test(value)))
  );
}

/** The parts of a name, in lower case, split as the core splits them. */
function parts(name: string): string[] {
  const found: string[] = [];
  let current = "";
  let afterLower = false;
  for (const c of name) {
    if (!/[A-Za-z0-9]/.test(c)) {
      if (current) found.push(current);
      current = "";
      afterLower = false;
      continue;
    }
    if (/[A-Z]/.test(c) && afterLower && current) {
      found.push(current);
      current = "";
    }
    current += c.toLowerCase();
    afterLower = /[a-z0-9]/.test(c);
  }
  if (current) found.push(current);
  return found;
}
