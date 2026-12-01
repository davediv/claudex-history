// The series a spend chart stacks (US-35): by source or by model, each in a
// colour that stays its own while the screen is open, whatever the period.

import { useRef } from "react";

import type { Spend } from "../bridge/generated/Spend";
import type { UsagePoint } from "../bridge/generated/UsagePoint";
import { knownSource } from "../ui/sources";
import { formatCost, formatTokens, tokensOf } from "../ui/spend";

export type Split = "source" | "model";
export type Metric = "tokens" | "cost";

/** The named colours, in fixed order; a series past them is Other. */
const SLOTS = 8;

/** One series: what it is, what it is called, and its colour. */
export type Series = { key: string; label: string; color: string };

/** A value of `metric` as it reads: tokens in full, or dollars estimated. */
export function formatValue(metric: Metric, value: number): string {
  return metric === "tokens" ? formatTokens(value) : formatCost(value);
}

/** What `spend` adds to a chart of `metric`. */
export function valueOf(spend: Spend, metric: Metric): number {
  return metric === "tokens" ? tokensOf(spend) : (spend.cost ?? 0);
}

/** The key and label of each part of `point` under `split`. */
function partsOf(
  point: UsagePoint,
  split: Split,
): { key: string; label: string; spend: Spend }[] {
  return split === "source"
    ? point.sources.map((part) => ({
        key: part.source,
        label: knownSource(part.source)?.name ?? part.source,
        spend: part.spend,
      }))
    : point.models.map((part) => ({
        key: part.model ?? "",
        label: part.model ?? "Unknown model",
        spend: part.spend,
      }));
}

/**
 * Gives each series its colour the first time it is seen and keeps it: a
 * period with fewer series does not repaint the rest (color follows the
 * entity, never its rank).
 */
export function useSeriesColors(): (split: Split, key: string) => string {
  const assigned = useRef(new Map<string, number>());
  return (split, key) => {
    const name = `${split}:${key}`;
    let slot = assigned.current.get(name);
    if (slot === undefined) {
      slot = [...assigned.current.keys()].filter((each) =>
        each.startsWith(`${split}:`),
      ).length;
      assigned.current.set(name, slot);
    }
    return slot < SLOTS ? `var(--chart-${slot + 1})` : "var(--chart-other)";
  };
}

/**
 * The series `points` stack under `split`, in the order of their colours,
 * and each point's value for each, of `metric`.
 */
export function stack(
  points: readonly UsagePoint[],
  split: Split,
  metric: Metric,
  colorOf: (split: Split, key: string) => string,
): { series: Series[]; values: number[][] } {
  const found = new Map<string, string>();
  for (const point of points) {
    for (const part of partsOf(point, split)) found.set(part.key, part.label);
  }
  const series = [...found.entries()]
    .map(([key, label]) => ({ key, label, color: colorOf(split, key) }))
    .sort((a, b) => slotOf(a.color) - slotOf(b.color));
  const values = points.map((point) => {
    const parts = partsOf(point, split);
    return series.map((each) => {
      const part = parts.find((candidate) => candidate.key === each.key);
      return part ? valueOf(part.spend, metric) : 0;
    });
  });
  return { series, values };
}

/** A colour's place in the fixed order; Other comes last. */
function slotOf(color: string): number {
  const match = /--chart-(\d+)/.exec(color);
  return match ? Number(match[1]) : SLOTS + 1;
}
