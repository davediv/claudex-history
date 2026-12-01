// How tokens and their API-equivalent estimates read (D-41).

import type { Spend } from "../bridge/generated/Spend";

const DOLLARS = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 2,
});

const COUNT = new Intl.NumberFormat("en-US");

const COMPACT = new Intl.NumberFormat("en-US", {
  notation: "compact",
  maximumFractionDigits: 1,
});

/** Every token of `spend`, reasoning being part of output. */
export function tokensOf(spend: Spend): number {
  const { input, cacheRead, cacheWrite, output } = spend.tokens;
  return input + cacheRead + cacheWrite + output;
}

/** A token count, in full: 678,813 tokens. */
export function formatTokens(count: number): string {
  return `${COUNT.format(count)} ${count === 1 ? "token" : "tokens"}`;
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
