// How tokens and their API-equivalent estimates read (D-41).

import type { Spend } from "../bridge/generated/Spend";
import type { TokenCounts } from "../bridge/generated/TokenCounts";
import { plural } from "./plural";

const DOLLARS = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 2,
});

const COMPACT = new Intl.NumberFormat("en-US", {
  notation: "compact",
  maximumFractionDigits: 1,
});

/** No tokens of any type. */
export const NO_TOKENS: TokenCounts = {
  input: 0,
  cacheRead: 0,
  cacheWrite: 0,
  output: 0,
  reasoning: 0,
};

/** No tokens, which cost nothing: a day, week or month without usage. */
export const NO_SPEND: Spend = { tokens: NO_TOKENS, cost: 0, unpriced: false };

/** Every token of `tokens`, reasoning being part of output. */
export function totalTokens(tokens: TokenCounts): number {
  return tokens.input + tokens.cacheRead + tokens.cacheWrite + tokens.output;
}

/** Every token of `spend`, reasoning being part of output. */
export function tokensOf(spend: Spend): number {
  return totalTokens(spend.tokens);
}

/** A token count, in full: 678,813 tokens. */
export function formatTokens(count: number): string {
  return plural(count, "token");
}

/** A token count, short: 679K. */
export function formatTokensShort(count: number): string {
  return COMPACT.format(count);
}

/** Dollars, as an estimate: $61.20 est. */
export function formatCost(dollars: number): string {
  return `${DOLLARS.format(dollars)} est.`;
}

/**
 * What `spend` cost, labelled an estimate, or its tokens when no price is
 * known (D-41).
 */
export function formatSpend(spend: Spend): string {
  return spend.cost === null
    ? formatTokens(tokensOf(spend))
    : formatCost(spend.cost);
}
