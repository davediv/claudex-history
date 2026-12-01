// The mock backend's copy of the core's usage figures (src-tauri/src/db/
// usage.rs, model/prices.rs): tokens added up and priced from the same
// bundled table, so `dev:mock` and the interface tests show the core's
// estimates.

import PRICES from "../../src-tauri/src/model/prices.json";
import { NO_SPEND, NO_TOKENS, totalTokens } from "../ui/spend";
import { dateOf, dayOf, mondayOf } from "../ui/time";
import type { Activity } from "./generated/Activity";
import type { ActivityDay } from "./generated/ActivityDay";
import type { Bucket } from "./generated/Bucket";
import type { DayRange } from "./generated/DayRange";
import type { Message } from "./generated/Message";
import type { Session } from "./generated/Session";
import type { UsagePoint } from "./generated/UsagePoint";
import type { UsageQuery } from "./generated/UsageQuery";
import type { UsageStats } from "./generated/UsageStats";
import type { ModelSpend } from "./generated/ModelSpend";
import type { Source } from "./generated/Source";
import type { SourceSpend } from "./generated/SourceSpend";
import type { Spend } from "./generated/Spend";
import type { TokenCounts } from "./generated/TokenCounts";
import type { UsageSummary } from "./generated/UsageSummary";
import { sessionKey } from "./keys";

type PriceEntry = (typeof PRICES.entries)[number] & { aliases?: string[] };

/** One source's tokens for one model, as a session or a reply records them. */
export type UsageEntry = {
  source: Source;
  model: string | null;
  tokens: TokenCounts;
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

/** Adds `value` to the list `map` holds at `key`, starting it if need be. */
function pushTo<K, V>(map: Map<K, V[]>, key: K, value: V): void {
  const list = map.get(key);
  if (list) list.push(value);
  else map.set(key, [value]);
}

/**
 * Whether the local day `day` is in `range`; usage of no known day is in a
 * range only when it has no bounds, as the core counts it.
 */
function inPeriod(range: DayRange, day: string | null): boolean {
  if (day === null) return range.from === null && range.to === null;
  return (
    (range.from === null || day >= range.from) &&
    (range.to === null || day <= range.to)
  );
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
    for (const entry of entries) pushTo(groups, key(entry), entry);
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

/** The first day of the day, week (from Monday) or month `day` is in. */
function bucketOf(bucket: Bucket, day: string): string {
  if (bucket === "day") return day;
  if (bucket === "month") return `${day.slice(0, 8)}01`;
  return dayOf(mondayOf(dateOf(day)));
}

/** The first day of the day, week or month after the one from `start`. */
function nextBucket(bucket: Bucket, start: string): string {
  const date = dateOf(start);
  if (bucket === "month") date.setMonth(date.getMonth() + 1, 1);
  else date.setDate(date.getDate() + (bucket === "week" ? 7 : 1));
  return dayOf(date);
}

/**
 * Every day, week or month of `query`'s period, earliest first, each with
 * what `points` holds for it, as the core lays them: from the one its first
 * day is in, or the first with usage when it has no start, to the one its
 * last day is in, or the last with usage when it has no end.
 */
function densePoints(
  query: UsageQuery,
  points: ReadonlyMap<string, readonly Dated[]>,
): UsagePoint[] {
  const used = [...points.keys()].sort();
  const firstUsed = used[0];
  const lastUsed = used.at(-1);
  const first =
    query.from === null ? firstUsed : bucketOf(query.bucket, query.from);
  const last = query.to === null ? lastUsed : bucketOf(query.bucket, query.to);
  if (first === undefined || last === undefined) return [];
  const later = (a: string, b: string | undefined) =>
    b !== undefined && b > a ? b : a;
  const earlier = (a: string, b: string | undefined) =>
    b !== undefined && b < a ? b : a;
  // Every bucket of the period; past the cap, from the first usage's on;
  // past it still, to the last usage's; past that, only those with usage.
  const fromUsage = later(first, firstUsed);
  const starts =
    bucketsBetween(query.bucket, first, last) ??
    bucketsBetween(query.bucket, fromUsage, last) ??
    bucketsBetween(query.bucket, fromUsage, earlier(last, lastUsed)) ??
    used;
  return starts.map((start) => {
    const entries = points.get(start);
    if (!entries) return { start, spend: NO_SPEND, sources: [], models: [] };
    const { spend, sources, models } = summarise(entries);
    return { start, spend, sources, models };
  });
}

/** The most points a chart is given, as the core's `MAX_POINTS`. */
const MAX_POINTS = 1_200;

/** The bucket starts from `first` to `last`, or null past `MAX_POINTS`. */
function bucketsBetween(
  bucket: Bucket,
  first: string,
  last: string,
): string[] | null {
  const starts: string[] = [];
  for (let start = first; start <= last; start = nextBucket(bucket, start)) {
    if (starts.length === MAX_POINTS) return null;
    starts.push(start);
  }
  return starts;
}

/**
 * The usage of `corpus`'s sessions, dated as the core dates it: what each
 * message carries at its quarter hour, and what the session records beyond
 * that at its last activity.
 */
function gather(corpus: UsageCorpus): Dated[] {
  const entries: Dated[] = [];
  for (const session of corpus.sessions) {
    const key = sessionKey(session);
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
      sessionKey(session),
      corpus.projectOf(session),
    ]),
  );
  const kept = gather(corpus).filter((entry) =>
    inPeriod(query, entry.time === null ? null : localDay(entry.time)),
  );

  const points = new Map<string, Dated[]>();
  const projects = new Map<number | null, Dated[]>();
  for (const entry of kept) {
    if (entry.time !== null) {
      pushTo(points, bucketOf(query.bucket, localDay(entry.time)), entry);
    }
    pushTo(projects, projectBySession.get(entry.session) ?? null, entry);
  }

  return {
    bucket: query.bucket,
    summary: summarise(kept),
    points: densePoints(query, points),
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
 * When the person worked over the period `range`, as the core's activity
 * command answers it: sessions by the local day they started, and prompts —
 * what the person typed, never context — by day, hour and weekday. A prompt
 * with no time of its own counts when its session started.
 */
export function mockActivity(range: DayRange, corpus: UsageCorpus): Activity {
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
    if (started && inPeriod(range, localDay(Date.parse(started)))) {
      dayEntry(localDay(Date.parse(started))).sessions += 1;
      activity.sessions += 1;
    }
    for (const message of corpus.messages(session)) {
      if (message.author !== "person") continue;
      const when = message.time ?? started ?? session.lastActive;
      if (!when) continue;
      const time = new Date(when);
      const day = localDay(time.getTime());
      if (!inPeriod(range, day)) continue;
      dayEntry(day).prompts += 1;
      activity.prompts += 1;
      activity.hours[time.getHours()] += 1;
      activity.weekdays[(time.getDay() + 6) % 7] += 1;
    }
  }
  activity.days = [...days.values()].sort((a, b) => a.day.localeCompare(b.day));
  return activity;
}
