// The mock backend's copy of the core's usage figures (src-tauri/src/db/
// usage.rs, model/prices.rs): tokens added up and priced from the same
// bundled table, so `dev:mock` and the interface tests show the core's
// estimates.

import PRICES from "../../src-tauri/src/model/prices.json";
import type { ModelSpend } from "./generated/ModelSpend";
import type { Source } from "./generated/Source";
import type { SourceSpend } from "./generated/SourceSpend";
import type { Spend } from "./generated/Spend";
import type { TokenCounts } from "./generated/TokenCounts";
import type { UsageSummary } from "./generated/UsageSummary";

type PriceEntry = (typeof PRICES.entries)[number] & { aliases?: string[] };

/** One source's tokens for one model, as a session or a reply records them. */
export type UsageEntry = {
  source: Source;
  model: string | null;
  tokens: TokenCounts;
};

const NO_TOKENS: TokenCounts = {
  input: 0,
  cacheRead: 0,
  cacheWrite: 0,
  output: 0,
  reasoning: 0,
};

/** `model` without a trailing date, as the core finds prices. */
function withoutDate(model: string): string | null {
  const match = /^(.*)-(\d{8}|\d{4}-\d{2}-\d{2})$/.exec(model);
  return match ? match[1] : null;
}

/** The bundled price of `model`, by its id, an alias, or its undated id. */
export function priceOf(model: string | null): PriceEntry | undefined {
  if (!model) return undefined;
  const entries = PRICES.entries as PriceEntry[];
  const names = (entry: PriceEntry, id: string) =>
    entry.model === id || (entry.aliases ?? []).includes(id);
  for (const id of [model, withoutDate(model)]) {
    const found = id && entries.find((entry) => names(entry, id));
    if (found) return found;
  }
  return undefined;
}

/** Every token of `tokens`, reasoning being part of output. */
export function totalTokens(tokens: TokenCounts): number {
  return tokens.input + tokens.cacheRead + tokens.cacheWrite + tokens.output;
}

function add(a: TokenCounts, b: TokenCounts): TokenCounts {
  return {
    input: a.input + b.input,
    cacheRead: a.cacheRead + b.cacheRead,
    cacheWrite: a.cacheWrite + b.cacheWrite,
    output: a.output + b.output,
    reasoning: a.reasoning + b.reasoning,
  };
}

/** What `entries` cost: priced tokens only, null when none is priced. */
export function spendOf(entries: readonly UsageEntry[]): Spend {
  let tokens = NO_TOKENS;
  let cost = 0;
  let priced = false;
  let unpriced = false;
  for (const entry of entries) {
    tokens = add(tokens, entry.tokens);
    if (totalTokens(entry.tokens) === 0) continue;
    const price = priceOf(entry.model);
    if (!price) {
      unpriced = true;
      continue;
    }
    priced = true;
    cost +=
      (entry.tokens.input * price.input +
        entry.tokens.cacheRead * price.cacheRead +
        entry.tokens.cacheWrite * price.cacheWrite +
        entry.tokens.output * price.output) /
      1_000_000;
  }
  const any = totalTokens(tokens) > 0;
  return { tokens, cost: !any ? 0 : priced ? cost : null, unpriced };
}

/** `entries` added up, in all and by source and model, as the core does. */
export function summarise(entries: readonly UsageEntry[]): UsageSummary {
  const by = <K>(key: (entry: UsageEntry) => K) => {
    const groups = new Map<K, UsageEntry[]>();
    for (const entry of entries) {
      groups.set(key(entry), [...(groups.get(key(entry)) ?? []), entry]);
    }
    return groups;
  };
  const sources: SourceSpend[] = [...by((entry) => entry.source)]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([source, group]) => ({ source, spend: spendOf(group) }));
  const models: ModelSpend[] = [...by((entry) => entry.model)]
    .sort(([a], [b]) => (a ?? "").localeCompare(b ?? ""))
    .map(([model, group]) => ({ model, spend: spendOf(group) }));
  return {
    spend: spendOf(entries),
    sources,
    models,
    unpricedModels: models
      .filter(
        (entry) =>
          entry.model !== null &&
          !priceOf(entry.model) &&
          totalTokens(entry.spend.tokens) > 0,
      )
      .map((entry) => entry.model as string),
  };
}
