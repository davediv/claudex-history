import { type KeyboardEvent, useCallback, useState } from "react";

import { type Backend, useCommand } from "../bridge";
import type { Activity } from "../bridge/generated/Activity";
import { runRevision, useIndexStatus } from "../shell/useIndexStatus";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { Segmented } from "../ui/Segmented";
import { type Cell, cellsOf, type Counted } from "./heatmap";
import type { Period } from "./period";

const COUNTED: readonly { value: Counted; label: string }[] = [
  { value: "sessions", label: "Sessions" },
  { value: "prompts", label: "Prompts" },
];

const WEEKDAYS = [
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
  "Sunday",
];

/** A heatmap cell's size and the gap between cells, in pixels. */
const CELL = 12;
const GAP = 3;

const LONG_DAY = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
  year: "numeric",
});
const MONTH = new Intl.DateTimeFormat("en-GB", { month: "short" });

/** A YYYY-MM-DD day as a local date. */
function dateOf(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year, month - 1, date);
}

/** What a day's cell says: its date and its exact counts. */
function cellLabel(cell: Cell): string {
  return `${LONG_DAY.format(dateOf(cell.day))}: ${plural(cell.sessions, "session")}, ${plural(cell.prompts, "prompt")}`;
}

/** An hour as a span: 14:00–15:00. */
function hourSpan(hour: number): string {
  const pad = (value: number) => String(value % 24).padStart(2, "0");
  return `${pad(hour)}:00–${pad(hour + 1)}:00`;
}

/** The places of the largest values of `counts`, most first, ties by place. */
function busiest(counts: readonly number[], how: number): number[] {
  return counts
    .map((count, at) => ({ count, at }))
    .filter((entry) => entry.count > 0)
    .sort((a, b) => b.count - a.count || a.at - b.at)
    .slice(0, how)
    .map((entry) => entry.at);
}

/**
 * When the person worked (US-37, D-60): sessions or prompts per day as a
 * calendar heatmap, and the busiest hours of the day and days of the week
 * in local time. Hovering or focusing a day shows its exact counts.
 */
export function ActivityView({ period }: { period: Period }) {
  const [counted, setCounted] = useState<Counted>("prompts");
  const revision = runRevision(useIndexStatus());
  const activity = useCommand(
    useCallback(
      (backend: Backend) =>
        backend.activity({ from: period.from, to: period.to }),
      [period.from, period.to],
    ),
    revision,
  );
  if (activity.status === "loading") {
    return <ProgressIndicator label="Counting…" />;
  }
  if (activity.status === "failed") {
    return (
      <NoticeBanner tone="error" title="The activity could not be shown">
        {activity.error.message}
      </NoticeBanner>
    );
  }
  const data = activity.data;
  if (data.sessions + data.prompts === 0) {
    return (
      <EmptyState
        title="No activity in this period"
        description="No session started and no prompt was typed in these days. Choose a longer period."
      />
    );
  }
  return (
    <>
      <section className="stats__section" aria-labelledby="stats-activity">
        <h3 id="stats-activity" className="stats__heading">
          Activity
        </h3>
        <p className="stats__total">
          <strong>{plural(data.sessions, "session")}</strong>
          {" · "}
          <strong>{plural(data.prompts, "prompt")}</strong>
        </p>
        <p className="stats__note">
          A prompt is a message you typed; text the tools added is not counted.
          Days and hours are in this Mac's time zone.
        </p>
        <div className="stats__chart-controls">
          <Segmented
            label="Count"
            options={COUNTED}
            value={counted}
            onChange={setCounted}
          />
        </div>
        <Heatmap activity={data} period={period} counted={counted} />
      </section>
      <section className="stats__section" aria-labelledby="stats-busiest">
        <h3 id="stats-busiest" className="stats__heading">
          Busiest hours and days
        </h3>
        <Busiest activity={data} />
      </section>
    </>
  );
}

function Heatmap({
  activity,
  period,
  counted,
}: {
  activity: Activity;
  period: Period;
  counted: Counted;
}) {
  const cells = cellsOf(activity.days, period, counted);
  const [focused, setFocused] = useState<string | null>(null);
  const [shown, setShown] = useState<string | null>(null);
  const weeks = (cells.at(-1)?.week ?? 0) + 1;
  const at = cells.findIndex((cell) => cell.day === focused);
  const stop = at >= 0 ? at : cells.length - 1;
  const current = cells.find((cell) => cell.day === shown);
  const months = cells.filter(
    (cell, index) =>
      index === 0 || cell.day.slice(5, 7) !== cells[index - 1].day.slice(5, 7),
  );

  function onKeyDown(event: KeyboardEvent<SVGRectElement>, index: number) {
    const moves: Record<string, number> = {
      ArrowUp: -1,
      ArrowDown: 1,
      ArrowLeft: -7,
      ArrowRight: 7,
    };
    let next: number | null = null;
    if (event.key in moves) next = index + moves[event.key];
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = cells.length - 1;
    if (next === null) return;
    event.preventDefault();
    const target = cells[Math.min(Math.max(next, 0), cells.length - 1)];
    setFocused(target.day);
    setShown(target.day);
    const element =
      event.currentTarget.ownerSVGElement?.querySelector<SVGRectElement>(
        `[data-day="${target.day}"]`,
      );
    element?.focus();
  }

  const width = weeks * (CELL + GAP);
  const height = 7 * (CELL + GAP) + 14;
  return (
    <div className="heatmap">
      <div className="heatmap__scroll">
        <svg
          width={width + 28}
          height={height}
          role="group"
          aria-label={`${counted === "sessions" ? "Sessions" : "Prompts"} per day, a cell per day; arrow keys move between days`}
        >
          {months.map((cell) => (
            <text
              key={`m-${cell.day}`}
              className="heatmap__label"
              x={28 + cell.week * (CELL + GAP)}
              y={10}
            >
              {MONTH.format(dateOf(cell.day))}
            </text>
          ))}
          {[0, 2, 4].map((weekday) => (
            <text
              key={`w-${weekday}`}
              className="heatmap__label"
              x={0}
              y={14 + weekday * (CELL + GAP) + CELL - 2}
            >
              {WEEKDAYS[weekday].slice(0, 3)}
            </text>
          ))}
          {cells.map((cell, index) => (
            <rect
              key={cell.day}
              data-day={cell.day}
              className={`heatmap__cell heatmap__cell--${cell.level}`}
              x={28 + cell.week * (CELL + GAP)}
              y={14 + cell.weekday * (CELL + GAP)}
              width={CELL}
              height={CELL}
              rx={2}
              tabIndex={index === stop ? 0 : -1}
              aria-label={cellLabel(cell)}
              onFocus={() => {
                setFocused(cell.day);
                setShown(cell.day);
              }}
              onMouseEnter={() => setShown(cell.day)}
              onKeyDown={(event) => onKeyDown(event, index)}
            >
              <title>{cellLabel(cell)}</title>
            </rect>
          ))}
        </svg>
      </div>
      <p className="heatmap__readout" role="status">
        {current
          ? cellLabel(current)
          : "Point at or focus a day for its counts."}
      </p>
      <p className="heatmap__legend" aria-hidden="true">
        Fewer
        {[0, 1, 2, 3, 4].map((level) => (
          <span
            key={level}
            className={`heatmap__swatch heatmap__cell--${level}`}
          />
        ))}
        More
      </p>
    </div>
  );
}

/** The busiest hours and weekdays, as bars and as words. */
function Busiest({ activity }: { activity: Activity }) {
  const hours = busiest(activity.hours, 3);
  const days = busiest(activity.weekdays, 2);
  return (
    <div className="busiest">
      <BarRow
        label="Prompts by hour of the day"
        counts={activity.hours}
        names={activity.hours.map((_, hour) => hourSpan(hour))}
        ticks={["00", "06", "12", "18", "23"]}
      />
      <p className="stats__total">
        Busiest hours:{" "}
        {hours
          .map(
            (hour) =>
              `${hourSpan(hour)} (${plural(activity.hours[hour], "prompt")})`,
          )
          .join(", ")}
      </p>
      <BarRow
        label="Prompts by day of the week"
        counts={activity.weekdays}
        names={WEEKDAYS}
        ticks={WEEKDAYS.map((name) => name.slice(0, 3))}
      />
      <p className="stats__total">
        Busiest days:{" "}
        {days
          .map(
            (day) =>
              `${WEEKDAYS[day]} (${plural(activity.weekdays[day], "prompt")})`,
          )
          .join(", ")}
      </p>
    </div>
  );
}

/** One measure as a row of bars, each naming its count on hover. */
function BarRow({
  label,
  counts,
  names,
  ticks,
}: {
  label: string;
  counts: readonly number[];
  names: readonly string[];
  ticks: readonly string[];
}) {
  const most = Math.max(1, ...counts);
  return (
    <figure className="bar-row">
      <div className="bar-row__bars" role="list" aria-label={label}>
        {counts.map((count, at) => (
          <span
            key={names[at]}
            role="listitem"
            className="bar-row__bar"
            style={{
              height: `${Math.max(count > 0 ? 6 : 1, (count / most) * 100)}%`,
            }}
            title={`${names[at]}: ${plural(count, "prompt")}`}
            aria-label={`${names[at]}: ${plural(count, "prompt")}`}
          />
        ))}
      </div>
      <div className="bar-row__ticks" aria-hidden="true">
        {ticks.map((tick) => (
          <span key={tick}>{tick}</span>
        ))}
      </div>
    </figure>
  );
}
