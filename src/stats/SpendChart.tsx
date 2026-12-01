import { useLayoutEffect, useRef, useState } from "react";

import type { Bucket } from "../bridge/generated/Bucket";
import type { UsagePoint } from "../bridge/generated/UsagePoint";
import { formatCost, formatTokensShort } from "../ui/spend";
import { BUCKETS, bucketLabel } from "./period";
import { formatValue, type Metric, type Series } from "./series";

/** The chart's height, in pixels. */
const HEIGHT = 180;
/** The width the chart takes until it is measured. */
const FALLBACK_WIDTH = 600;
/** The surface between stacked segments, in pixels. */
const GAP = 2;
/** The rounding of a bar's top, in pixels. */
const RADIUS = 4;

type SpendChartProps = {
  bucket: Bucket;
  metric: Metric;
  points: readonly UsagePoint[];
  series: readonly Series[];
  /** Each point's value for each series, in `series` order. */
  values: readonly number[][];
};

/** A round number at or above `max`, for the chart's top: 1, 2 or 5 × 10ⁿ. */
function niceMax(max: number): number {
  if (max <= 0) return 1;
  const power = 10 ** Math.floor(Math.log10(max));
  const step = [1, 2, 5, 10].find((each) => each * power >= max) ?? 10;
  return step * power;
}

/** A bar segment with its top corners rounded, as an SVG path. */
function roundedTop(x: number, y: number, w: number, h: number, r: number) {
  const radius = Math.min(r, w / 2, h);
  return `M${x},${y + h} V${y + radius} Q${x},${y} ${x + radius},${y} H${x + w - radius} Q${x + w},${y} ${x + w},${y + radius} V${y + h} Z`;
}

/**
 * Tokens or estimated cost over time as stacked bars, one segment per
 * series, with its legend and every figure as a table (US-35). Each
 * segment names its value on hover; the table reads them all as text.
 */
export function SpendChart({
  bucket,
  metric,
  points,
  series,
  values,
}: SpendChartProps) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(FALLBACK_WIDTH);

  useLayoutEffect(() => {
    const element = box.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry.contentRect.width > 0) setWidth(entry.contentRect.width);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Each bar's height, and the tallest's.
  const totals = values.map((row) =>
    row.reduce((sum, value) => sum + value, 0),
  );
  // Folded, not spread: a long period has more bars than a call takes
  // arguments.
  const peak = totals.reduce((most, total) => Math.max(most, total), 0);
  const top = niceMax(peak);
  const slot = width / Math.max(points.length, 1);
  const bar = Math.max(2, Math.min(slot * 0.7, 40));
  const scale = (value: number) => (value / top) * HEIGHT;
  const what = metric === "tokens" ? "Tokens" : "Estimated cost";
  // Its figures fill the table's body only while the table is open.
  const [figuresOpen, setFiguresOpen] = useState(false);

  return (
    <figure className="spend-chart">
      <div className="spend-chart__scale" aria-hidden="true">
        <span>
          {metric === "tokens" ? formatTokensShort(top) : formatCost(top)}
        </span>
        <span>0</span>
      </div>
      <div ref={box} className="spend-chart__plot">
        <svg
          width={width}
          height={HEIGHT}
          viewBox={`0 0 ${width} ${HEIGHT}`}
          role="img"
          aria-label={`${what} per ${bucket}, ${points.length} ${bucket}s, the most ${formatValue(metric, peak)}. The figures are in the table below.`}
        >
          {[0, 0.5, 1].map((share) => (
            <line
              key={share}
              className="spend-chart__grid"
              x1={0}
              x2={width}
              y1={HEIGHT - share * HEIGHT}
              y2={HEIGHT - share * HEIGHT}
            />
          ))}
          {points.map((point, at) => {
            const x = at * slot + (slot - bar) / 2;
            let base = HEIGHT;
            const last = values[at].reduce(
              (found, value, index) => (value > 0 ? index : found),
              -1,
            );
            return (
              <g key={point.start}>
                {series.map((each, index) => {
                  const value = values[at][index];
                  if (value <= 0) return null;
                  const full = scale(value);
                  const h = Math.max(1, full - (index === last ? 0 : GAP));
                  const y = base - full;
                  base -= full;
                  const label = `${bucketLabel(bucket, point.start)} · ${each.label}: ${formatValue(metric, value)}`;
                  return (
                    <path
                      key={each.key}
                      className="spend-chart__segment"
                      d={
                        index === last
                          ? roundedTop(x, y, bar, h, RADIUS)
                          : `M${x},${y + (full - h)} h${bar} v${h} h${-bar} Z`
                      }
                      fill={each.color}
                    >
                      <title>{label}</title>
                    </path>
                  );
                })}
              </g>
            );
          })}
        </svg>
        <div className="spend-chart__axis" aria-hidden="true">
          <span>{points[0] && bucketLabel(bucket, points[0].start)}</span>
          {points.length > 1 && (
            <span>{bucketLabel(bucket, points[points.length - 1].start)}</span>
          )}
        </div>
      </div>
      <figcaption>
        <ul className="spend-chart__legend" aria-label="Series">
          {series.map((each) => (
            <li key={each.key}>
              <span
                className="spend-chart__swatch"
                style={{ background: each.color }}
                aria-hidden="true"
              />
              {each.label}
            </li>
          ))}
        </ul>
      </figcaption>
      <details
        className="spend-chart__figures"
        onToggle={(event) => setFiguresOpen(event.currentTarget.open)}
      >
        <summary>Figures as a table</summary>
        <table>
          <caption className="visually-hidden">
            {what} per {bucket}, by series
          </caption>
          <thead>
            <tr>
              <th scope="col">
                {BUCKETS.find((each) => each.value === bucket)?.label}
              </th>
              {series.map((each) => (
                <th key={each.key} scope="col">
                  {each.label}
                </th>
              ))}
              <th scope="col">Total</th>
            </tr>
          </thead>
          {figuresOpen && (
            <tbody>
              {points.map((point, at) => (
                <tr key={point.start}>
                  <th scope="row">{bucketLabel(bucket, point.start)}</th>
                  {series.map((each, index) => (
                    <td key={each.key}>
                      {formatValue(metric, values[at][index])}
                    </td>
                  ))}
                  <td>{formatValue(metric, totals[at])}</td>
                </tr>
              ))}
            </tbody>
          )}
        </table>
      </details>
    </figure>
  );
}
