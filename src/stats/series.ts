// The series a spend chart stacks (US-35): by source or by model, each in a
// colour that stays its own while the screen is open, whatever the period.

import { useCallback, useRef } from "react";

import type { Spend } from "../bridge/generated/Spend";
import type { UsagePoint } from "../bridge/generated/UsagePoint";
import { sourceName } from "../ui/sources";
import { formatCost, formatTokens, tokensOf } from "../ui/spend";

export type Split = "source" | "model";
export type Metric = "tokens" | "cost";

/** The named colours, in fixed order; a series past them is Other. */
const SLOTS = 8;

/** One series: what it is, what it is called, its colour's slot and colour. */
export type Series = {
  key: string;
  label: string;
  slot: number;
  color: string;
};

/** A series' place in the order of colours, kept while the screen is open. */
export type SlotOf = (split: Split, key: string) => number;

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
        label: sourceName(part.source),
        spend: part.spend,
      }))
    : point.models.map((part) => ({
        key: part.model ?? "",
        label: part.model ?? "Unknown model",
        spend: part.spend,
      }));
}

/**
 * Gives each series of a split its colour's slot the first time it is seen
 * and keeps it: a period with fewer series does not repaint the rest (color
 * follows the entity, never its rank). The function keeps its identity.
 */
export function useSeriesSlots(): SlotOf {
  const assigned = useRef(new Map<Split, Map<string, number>>());
  return useCallback((split, key) => {
    let slots = assigned.current.get(split);
    if (!slots) {
      slots = new Map();
      assigned.current.set(split, slots);
    }
    let slot = slots.get(key);
    if (slot === undefined) {
      slot = slots.size;
      slots.set(key, slot);
    }
    return slot;
  }, []);
}

/** The colour of the slot `slot`: one of the named ones, or Other past them. */
function slotColor(slot: number): string {
  return slot < SLOTS ? `var(--chart-${slot + 1})` : "var(--chart-other)";
}

/**
 * The series `points` stack under `split`, in the order of their colours,
 * and each point's value for each, of `metric`.
 */
export function stack(
  points: readonly UsagePoint[],
  split: Split,
  metric: Metric,
  slotOf: SlotOf,
): { series: Series[]; values: number[][] } {
  const found = new Map<string, string>();
  for (const point of points) {
    for (const part of partsOf(point, split)) found.set(part.key, part.label);
  }
  const series = [...found.entries()]
    .map(([key, label]) => {
      const slot = slotOf(split, key);
      return { key, label, slot, color: slotColor(slot) };
    })
    .sort((a, b) => a.slot - b.slot);
  const values = points.map((point) => {
    const parts = partsOf(point, split);
    return series.map((each) => {
      const part = parts.find((candidate) => candidate.key === each.key);
      return part ? valueOf(part.spend, metric) : 0;
    });
  });
  return { series, values };
}
