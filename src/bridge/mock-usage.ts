// The mock backend's copy of the core's usage figures (src-tauri/src/db/
// usage.rs, model/prices.rs): tokens added up and priced from the same
// bundled table, so `dev:mock` and the interface tests show the core's
// estimates.

import PRICES from "../../src-tauri/src/model/prices.json";
import { bucketStart, dayOf } from "../stats/period";
import type { Activity } from "./generated/Activity";
import type { ActivityDay } from "./generated/ActivityDay";
import type { ActivityQuery } from "./generated/ActivityQuery";
import type { Message } from "./generated/Message";
import type { Session } from "./generated/Session";
import type { UsageQuery } from "./generated/UsageQuery";
import type { UsageStats } from "./generated/UsageStats";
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

/** The usage the mock's stats add up, and where each session belongs. */
export type UsageCorpus = {
  /** Every session that counts, subagents included. */
  sessions: readonly Session[];
  /** Each session's messages, by `<source>:<id>`. */
  messages: (session: Session) => readonly Message[];
  /** The project a session is in. */
  projectOf: (session: Session) => number | null;
  projectName: (id: number) => string | null;
};

/** A quarter hour, in milliseconds: the stretch the core dates usage by. */
const QUARTER_HOUR = 15 * 60 * 1000;

type Dated = UsageEntry & { session: string; time: number | null };

/** `time`'s local day, as YYYY-MM-DD. */
function localDay(time: number): string {
  return dayOf(new Date(time));
}

/**
 * The usage of `corpus`'s sessions, dated as the core dates it: what each
 * message carries at its quarter hour, and what the session records beyond
 * that at its last activity.
 */
function gather(corpus: UsageCorpus): Dated[] {
  const entries: Dated[] = [];
  for (const session of corpus.sessions) {
    const key = `${session.source}:${session.id}`;
    const last = session.lastActive ? Date.parse(session.lastActive) : null;
    const carried = new Map<string | null, TokenCounts>();
    for (const message of corpus.messages(session)) {
      const usage = message.usage;
      if (!usage || totalTokens(usage.tokens) === 0) continue;
      const time = message.time
        ? Math.floor(Date.parse(message.time) / QUARTER_HOUR) * QUARTER_HOUR
        : last;
      carried.set(
        usage.model,
        add(carried.get(usage.model) ?? NO_TOKENS, usage.tokens),
      );
      entries.push({
        session: key,
        source: session.source,
        model: usage.model,
        tokens: usage.tokens,
        time,
      });
    }
    for (const usage of session.usage) {
      const on = carried.get(usage.model) ?? NO_TOKENS;
      const rest: TokenCounts = {
        input: Math.max(0, usage.tokens.input - on.input),
        cacheRead: Math.max(0, usage.tokens.cacheRead - on.cacheRead),
        cacheWrite: Math.max(0, usage.tokens.cacheWrite - on.cacheWrite),
        output: Math.max(0, usage.tokens.output - on.output),
        reasoning: Math.max(0, usage.tokens.reasoning - on.reasoning),
      };
      if (totalTokens(rest) + rest.reasoning === 0) continue;
      entries.push({
        session: key,
        source: session.source,
        model: usage.model,
        tokens: rest,
        time: last,
      });
    }
  }
  return entries;
}

/**
 * Usage over `query`'s period, by day, week or month, with the period's
 * totals and each project's, as the core's stats command answers it.
 */
export function mockUsageStats(
  query: UsageQuery,
  corpus: UsageCorpus,
): UsageStats {
  const projectBySession = new Map(
    corpus.sessions.map((session) => [
      `${session.source}:${session.id}`,
      corpus.projectOf(session),
    ]),
  );
  const holds = (day: string | null) =>
    day === null
      ? query.from === null && query.to === null
      : (query.from === null || day >= query.from) &&
        (query.to === null || day <= query.to);
  const kept = gather(corpus).filter((entry) =>
    holds(entry.time === null ? null : localDay(entry.time)),
  );

  const points = new Map<string, Dated[]>();
  const projects = new Map<number | null, Dated[]>();
  for (const entry of kept) {
    if (entry.time !== null) {
      const start = bucketStart(query.bucket, localDay(entry.time));
      points.set(start, [...(points.get(start) ?? []), entry]);
    }
    const project = projectBySession.get(entry.session) ?? null;
    projects.set(project, [...(projects.get(project) ?? []), entry]);
  }

  return {
    bucket: query.bucket,
    summary: summarise(kept),
    points: [...points.entries()]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([start, entries]) => {
        const { spend, sources, models } = summarise(entries);
        return { start, spend, sources, models };
      }),
    projects: [...projects.entries()]
      .map(([id, entries]) => ({
        id,
        name: id === null ? null : corpus.projectName(id),
        sessions: new Set(entries.map((entry) => entry.session)).size,
        spend: spendOf(entries),
      }))
      .sort(
        (a, b) =>
          totalTokens(b.spend.tokens) - totalTokens(a.spend.tokens) ||
          (a.name ?? "").localeCompare(b.name ?? "") ||
          (a.id ?? -1) - (b.id ?? -1),
      ),
  };
}

/**
 * When the person worked over `query`'s period, as the core's activity
 * command answers it: sessions by the local day they started, and prompts —
 * what the person typed, never context — by day, hour and weekday. A prompt
 * with no time of its own counts when its session started.
 */
export function mockActivity(
  query: ActivityQuery,
  corpus: UsageCorpus,
): Activity {
  const holds = (day: string) =>
    (query.from === null || day >= query.from) &&
    (query.to === null || day <= query.to);
  const days = new Map<string, ActivityDay>();
  const dayEntry = (day: string) => {
    let found = days.get(day);
    if (!found) {
      found = { day, sessions: 0, prompts: 0 };
      days.set(day, found);
    }
    return found;
  };
  const activity: Activity = {
    days: [],
    hours: Array.from({ length: 24 }, () => 0),
    weekdays: Array.from({ length: 7 }, () => 0),
    sessions: 0,
    prompts: 0,
  };
  for (const session of corpus.sessions) {
    const started = session.started ?? null;
    if (started && holds(localDay(Date.parse(started)))) {
      dayEntry(localDay(Date.parse(started))).sessions += 1;
      activity.sessions += 1;
    }
    for (const message of corpus.messages(session)) {
      if (message.author !== "person") continue;
      const when = message.time ?? started ?? session.lastActive;
      if (!when) continue;
      const time = new Date(when);
      const day = localDay(time.getTime());
      if (!holds(day)) continue;
      dayEntry(day).prompts += 1;
      activity.prompts += 1;
      activity.hours[time.getHours()] += 1;
      activity.weekdays[(time.getDay() + 6) % 7] += 1;
    }
  }
  activity.days = [...days.values()].sort((a, b) => a.day.localeCompare(b.day));
  return activity;
}
