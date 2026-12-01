import { useCallback, useState } from "react";

import { type Backend, useCommand } from "../bridge";
import type { Bucket } from "../bridge/generated/Bucket";
import type { UsagePoint } from "../bridge/generated/UsagePoint";
import type { UsageStats } from "../bridge/generated/UsageStats";
import {
  runRevision,
  useIndexRunning,
  useIndexStatus,
} from "../shell/useIndexStatus";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { Segmented } from "../ui/Segmented";
import { formatCost, formatTokens, tokensOf } from "../ui/spend";
import {
  BUCKETS,
  bucketsOf,
  type Period,
  periodOf,
  type Preset,
  PRESETS,
} from "./period";
import { type Metric, type Split, stack, useSeriesColors } from "./series";
import { ActivityView } from "./ActivityView";
import { SpendChart } from "./SpendChart";
import "./stats.css";

const SPLITS: readonly { value: Split; label: string }[] = [
  { value: "source", label: "By source" },
  { value: "model", label: "By model" },
];

const METRICS: readonly { value: Metric; label: string }[] = [
  { value: "tokens", label: "Tokens" },
  { value: "cost", label: "Estimated cost" },
];

/** The stats screen's views (D-60). */
type View = "spend" | "activity";

const VIEWS: readonly { value: View; label: string }[] = [
  { value: "spend", label: "Spend" },
  { value: "activity", label: "Activity" },
];

/**
 * The stats screen (US-35, US-36, US-37, D-60): what was spent and where —
 * tokens and their API-equivalent estimate per day, week or month, split by
 * source or by model, and each project's share of the period — and when the
 * person worked. Every session counts, whatever the list filter (D-57); a
 * model without a price shows tokens only (D-41).
 */
export function Stats() {
  const [view, setView] = useState<View>("spend");
  const [bucket, setBucket] = useState<Bucket>("day");
  const [preset, setPreset] = useState<Preset>("30d");
  const [custom, setCustom] = useState<Period>({ from: null, to: null });
  const [split, setSplit] = useState<Split>("source");
  const [metric, setMetric] = useState<Metric>("tokens");
  // A series keeps its colour while the screen is open, whatever the period.
  const colorOf = useSeriesColors();
  const period = periodOf(preset, custom);
  // The figures read again once each indexing run ends.
  const revision = runRevision(useIndexStatus());
  const partial = useIndexRunning();
  const stats = useCommand(
    useCallback(
      (backend: Backend) =>
        backend.usageStats({ bucket, from: period.from, to: period.to }),
      [bucket, period.from, period.to],
    ),
    revision,
  );

  return (
    <div className="stats">
      <header className="stats__header">
        <h2 className="stats__title">Stats</h2>
        <Segmented
          label="View"
          options={VIEWS}
          value={view}
          onChange={setView}
        />
        <div className="stats__controls" role="group" aria-label="Period">
          <Segmented
            label="Period"
            options={PRESETS}
            value={preset}
            onChange={setPreset}
          />
          {preset === "custom" && (
            <span className="stats__dates">
              <label>
                From
                <input
                  type="date"
                  value={custom.from ?? ""}
                  onChange={(event) =>
                    setCustom({ ...custom, from: event.target.value || null })
                  }
                />
              </label>
              <label>
                To
                <input
                  type="date"
                  value={custom.to ?? ""}
                  onChange={(event) =>
                    setCustom({ ...custom, to: event.target.value || null })
                  }
                />
              </label>
            </span>
          )}
          {view === "spend" && (
            <Segmented
              label="Split by time"
              options={BUCKETS}
              value={bucket}
              onChange={setBucket}
            />
          )}
        </div>
      </header>
      {partial && (
        <NoticeBanner tone="warning" title="These figures are partial">
          Indexing is still running, so sessions not read yet are missing.
        </NoticeBanner>
      )}
      {view === "activity" && <ActivityView period={period} />}
      {view === "spend" && stats.status === "loading" && (
        <ProgressIndicator label="Adding up…" />
      )}
      {view === "spend" && stats.status === "failed" && (
        <NoticeBanner tone="error" title="The stats could not be shown">
          {stats.error.message}
        </NoticeBanner>
      )}
      {view === "spend" && stats.status === "ready" && (
        <StatsBody
          stats={stats.data}
          period={period}
          colorOf={colorOf}
          split={split}
          onSplitChange={setSplit}
          metric={metric}
          onMetricChange={setMetric}
        />
      )}
    </div>
  );
}

function StatsBody({
  stats,
  period,
  colorOf,
  split,
  onSplitChange,
  metric,
  onMetricChange,
}: {
  stats: UsageStats;
  period: Period;
  colorOf: (split: Split, key: string) => string;
  split: Split;
  onSplitChange: (split: Split) => void;
  metric: Metric;
  onMetricChange: (metric: Metric) => void;
}) {
  const { summary } = stats;
  const tokens = tokensOf(summary.spend);
  if (tokens === 0) {
    return (
      <EmptyState
        title="No usage in this period"
        description="Neither Claude Code nor Codex recorded tokens in these days. Choose a longer period."
      />
    );
  }
  // Each bar stands at its time, the days, weeks or months with none too.
  const points = withEmpty(stats.points, stats.bucket, period);
  const { series, values } = stack(points, split, metric, colorOf);
  const unpriced = summary.unpricedModels;
  return (
    <>
      <section className="stats__section" aria-labelledby="stats-spend">
        <h3 id="stats-spend" className="stats__heading">
          Spend over time
        </h3>
        <p className="stats__total">
          <strong>{formatTokens(tokens)}</strong>
          {summary.spend.cost !== null && (
            <>
              {" · "}
              <strong>{formatCost(summary.spend.cost)}</strong>
            </>
          )}
        </p>
        <p className="stats__note">
          Dollar figures are API-equivalent estimates from the prices bundled
          with this version of Claudex History; your plan may cost something
          else. Every session counts, headless runs and subagents included.
        </p>
        {unpriced.length > 0 && (
          <p className="stats__note" role="note">
            {unpriced.join(", ")} {unpriced.length === 1 ? "has" : "have"} no
            price, so {unpriced.length === 1 ? "its" : "their"} tokens count and{" "}
            {unpriced.length === 1 ? "its" : "their"} cost does not.
          </p>
        )}
        <div className="stats__chart-controls">
          <Segmented
            label="Show"
            options={METRICS}
            value={metric}
            onChange={onMetricChange}
          />
          <Segmented
            label="Split"
            options={SPLITS}
            value={split}
            onChange={onSplitChange}
          />
        </div>
        <SpendChart
          bucket={stats.bucket}
          metric={metric}
          points={points}
          series={series}
          values={values}
        />
      </section>
      <section className="stats__section" aria-labelledby="stats-projects">
        <h3 id="stats-projects" className="stats__heading">
          Spend per project
        </h3>
        <table className="stats__ranking" aria-labelledby="stats-projects">
          <thead>
            <tr>
              <th scope="col">Project</th>
              <th scope="col">Sessions</th>
              <th scope="col">Tokens</th>
              <th scope="col">Estimated cost</th>
            </tr>
          </thead>
          <tbody>
            {stats.projects.map((project) => (
              <tr key={project.id ?? "none"}>
                <th scope="row">{project.name ?? "No project"}</th>
                <td>{project.sessions}</td>
                <td>{formatTokens(tokensOf(project.spend))}</td>
                <td>
                  {project.spend.cost === null
                    ? "Tokens only"
                    : formatCost(project.spend.cost)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </>
  );
}

/** `points` with an empty point for each bucket of the period without one. */
function withEmpty(
  points: readonly UsagePoint[],
  bucket: Bucket,
  period: Period,
): UsagePoint[] {
  const held = new Map(points.map((point) => [point.start, point]));
  const starts = points.map((point) => point.start);
  return bucketsOf(bucket, period, starts).map(
    (start) =>
      held.get(start) ?? {
        start,
        spend: {
          tokens: {
            input: 0,
            cacheRead: 0,
            cacheWrite: 0,
            output: 0,
            reasoning: 0,
          },
          cost: 0,
          unpriced: false,
        },
        sources: [],
        models: [],
      },
  );
}
