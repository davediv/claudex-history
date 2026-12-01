import { useCallback, useMemo, useState } from "react";

import { type Backend, useCommand } from "../bridge";
import type { Bucket } from "../bridge/generated/Bucket";
import type { UsageStats } from "../bridge/generated/UsageStats";
import {
  runRevision,
  useIndexRunning,
  useRevision,
} from "../shell/useIndexStatus";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { Segmented } from "../ui/Segmented";
import { formatCost, formatTokens, tokensOf } from "../ui/spend";
import {
  BUCKETS,
  isPeriodDay,
  type Period,
  periodOf,
  type Preset,
  PRESETS,
} from "./period";
import {
  type Metric,
  type SlotOf,
  type Split,
  stack,
  useSeriesSlots,
} from "./series";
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

/** How the spend view is split and shown, which holds across views. */
type SpendOptions = {
  split: Split;
  onSplitChange: (split: Split) => void;
  metric: Metric;
  onMetricChange: (metric: Metric) => void;
  /** Each series' colour, kept while the screen is open. */
  slotOf: SlotOf;
};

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
  const slotOf = useSeriesSlots();
  const period = periodOf(preset, custom);
  const partial = useIndexRunning();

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
        <div
          className="stats__controls"
          role="group"
          aria-label={view === "spend" ? "Period and split" : "Period"}
        >
          <Segmented
            label="Period"
            options={PRESETS}
            value={preset}
            onChange={setPreset}
          />
          {preset === "custom" && (
            <span className="stats__dates">
              <DayField
                label="From"
                day={custom.from}
                onChange={(from) => setCustom((held) => ({ ...held, from }))}
              />
              <DayField
                label="To"
                day={custom.to}
                onChange={(to) => setCustom((held) => ({ ...held, to }))}
              />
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
      {view === "spend" && (
        <SpendView
          bucket={bucket}
          period={period}
          split={split}
          onSplitChange={setSplit}
          metric={metric}
          onMetricChange={setMetric}
          slotOf={slotOf}
        />
      )}
    </div>
  );
}

/**
 * A day the period starts or ends on, typed or picked. It shows what is
 * typed, and tells `onChange` only of a real day from 1970 on, or of no
 * day once it is emptied, so a year half typed never reaches the core.
 */
function DayField({
  label,
  day,
  onChange,
}: {
  label: string;
  day: string | null;
  onChange: (day: string | null) => void;
}) {
  const [typed, setTyped] = useState(day ?? "");
  return (
    <label>
      {label}
      <input
        type="date"
        min="1970-01-01"
        value={typed}
        onChange={(event) => {
          const value = event.target.value;
          setTyped(value);
          if (value === "") onChange(null);
          else if (isPeriodDay(value)) onChange(value);
        }}
      />
    </label>
  );
}

/**
 * The spend view: the period's usage, fetched while the view shows and
 * again once each indexing run ends.
 */
function SpendView({
  bucket,
  period,
  ...options
}: SpendOptions & { bucket: Bucket; period: Period }) {
  const revision = useRevision(runRevision);
  const stats = useCommand(
    useCallback(
      (backend: Backend) =>
        backend.usageStats({ bucket, from: period.from, to: period.to }),
      [bucket, period.from, period.to],
    ),
    revision,
  );
  if (stats.status === "loading")
    return <ProgressIndicator label="Adding up…" />;
  if (stats.status === "failed") {
    return (
      <NoticeBanner tone="error" title="The stats could not be shown">
        {stats.error.message}
      </NoticeBanner>
    );
  }
  return <StatsBody stats={stats.data} {...options} />;
}

/**
 * What the period's usage adds up to: its tokens and estimated cost, as
 * stacked bars over time with their figures as a table, then each
 * project's share of it (US-35, US-36); or that there was none.
 */
function StatsBody({
  stats,
  split,
  onSplitChange,
  metric,
  onMetricChange,
  slotOf,
}: SpendOptions & { stats: UsageStats }) {
  const { summary, points } = stats;
  const tokens = tokensOf(summary.spend);
  // The core gives every day, week or month of the period, the empty ones
  // too, so each bar stands at its time.
  const { series, values } = useMemo(
    () => stack(points, split, metric, slotOf),
    [points, split, metric, slotOf],
  );
  if (tokens === 0) {
    return (
      <EmptyState
        title="No usage in this period"
        description="Neither Claude Code nor Codex recorded tokens in these days. Choose a longer period."
      />
    );
  }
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
