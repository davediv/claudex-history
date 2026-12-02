import {
  type FocusEvent,
  type KeyboardEvent,
  memo,
  type MouseEvent,
  useCallback,
  useMemo,
  useState,
} from "react";

import { type Backend, useCommand } from "../bridge";
import type { Activity } from "../bridge/generated/Activity";
import { runRevision, useRevision } from "../shell/useIndexStatus";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { Segmented } from "../ui/Segmented";
import { isShortcut } from "../shortcuts/registry";
import { dateOf, formatLongDay, formatMonth } from "../ui/time";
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

/** What a day's cell says: its date and its exact counts. */
function cellLabel(cell: Cell): string {
  return `${formatLongDay(dateOf(cell.day))}: ${plural(cell.sessions, "session")}, ${plural(cell.prompts, "prompt")}`;
}

/** An hour as a span: 14:00–15:00. */
function hourSpan(hour: number): string {
  const pad = (value: number) => String(value % 24).padStart(2, "0");
  return `${pad(hour)}:00–${pad(hour + 1)}:00`;
}

/**
 * The places of the `limit` largest values of `counts`, most first, ties by
 * place.
 */
function busiest(counts: readonly number[], limit: number): number[] {
  return counts
    .map((count, at) => ({ count, at }))
    .filter((entry) => entry.count > 0)
    .sort((a, b) => b.count - a.count || a.at - b.at)
    .slice(0, limit)
    .map((entry) => entry.at);
}

/**
 * When the person worked (US-37, D-60): sessions or prompts per day as a
 * calendar heatmap, and the busiest hours of the day and days of the week
 * in local time. Hovering or focusing a day shows its exact counts.
 */
export function ActivityView({ period }: { period: Period }) {
  const [counted, setCounted] = useState<Counted>("prompts");
  const revision = useRevision(runRevision);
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
        <Heatmap
          activity={data}
          from={period.from}
          to={period.to}
          counted={counted}
        />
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

/** The heatmap's days laid out, each with what it says, and its months. */
type Layout = {
  cells: readonly Cell[];
  /** Each cell's label, by its place in `cells`. */
  labels: readonly string[];
  /** Where each day is in `cells`, by its YYYY-MM-DD. */
  places: ReadonlyMap<string, number>;
  /** The first cell of each month, which its label stands over. */
  months: readonly Cell[];
  weeks: number;
};

/** The day a heatmap event happened on, from its cell's `data-day`. */
function dayOfEvent(event: { target: EventTarget }): string | null {
  const target = event.target as Element;
  return target.closest?.("[data-day]")?.getAttribute("data-day") ?? null;
}

/**
 * The period's days as a calendar heatmap of `counted` (US-37): the grid,
 * the counts of the day pointed at or focused, read out as they change,
 * and the legend of its shades.
 */
function Heatmap({
  activity,
  from,
  to,
  counted,
}: {
  activity: Activity;
  from: string | null;
  to: string | null;
  counted: Counted;
}) {
  const layout = useMemo((): Layout => {
    const cells = cellsOf(activity.days, { from, to }, counted);
    return {
      cells,
      labels: cells.map(cellLabel),
      places: new Map(cells.map((cell, at) => [cell.day, at])),
      months: cells.filter(
        (cell, index) =>
          index === 0 ||
          cell.day.slice(5, 7) !== cells[index - 1].day.slice(5, 7),
      ),
      weeks: (cells.at(-1)?.week ?? 0) + 1,
    };
  }, [activity, from, to, counted]);
  // The day that is the grid's one Tab stop, and the day whose counts show.
  const [focused, setFocused] = useState<string | null>(null);
  const [shown, setShown] = useState<string | null>(null);
  const at = focused === null ? undefined : layout.places.get(focused);
  const stop = at ?? layout.cells.length - 1;
  const current = shown === null ? undefined : layout.places.get(shown);

  const onFocusDay = useCallback((day: string) => {
    setFocused(day);
    setShown(day);
  }, []);

  return (
    <div className="heatmap">
      <div className="heatmap__scroll">
        <HeatmapGrid
          layout={layout}
          counted={counted}
          stop={stop}
          onFocusDay={onFocusDay}
          onPointDay={setShown}
        />
      </div>
      <p className="heatmap__readout" role="status">
        {current === undefined
          ? "Point at or focus a day for its counts."
          : layout.labels[current]}
      </p>
      <p className="heatmap__legend" aria-hidden="true">
        Fewer
        {[0, 1, 2, 3, 4].map((level) => (
          <span
            key={level}
            className={`heatmap__swatch heatmap__swatch--${level}`}
          />
        ))}
        More
      </p>
    </div>
  );
}

/**
 * The heatmap's cells, a day each, in weeks from Monday: one Tab stop, the
 * cell at `stop`, which the arrow keys move. It renders again only when its
 * layout or its stop does, not as days are pointed at.
 */
const HeatmapGrid = memo(function HeatmapGrid({
  layout,
  counted,
  stop,
  onFocusDay,
  onPointDay,
}: {
  layout: Layout;
  counted: Counted;
  stop: number;
  onFocusDay: (day: string) => void;
  onPointDay: (day: string) => void;
}) {
  const { cells, labels, places, months, weeks } = layout;

  function onKeyDown(event: KeyboardEvent<SVGSVGElement>) {
    if (!isShortcut("chartMove", event)) return;
    const day = dayOfEvent(event);
    const index = day === null ? undefined : places.get(day);
    if (index === undefined) return;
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
    onFocusDay(target.day);
    event.currentTarget
      .querySelector<SVGRectElement>(`[data-day="${target.day}"]`)
      ?.focus();
  }

  const width = weeks * (CELL + GAP);
  const height = 7 * (CELL + GAP) + 14;
  return (
    <svg
      width={width + 28}
      height={height}
      role="group"
      aria-label={`${counted === "sessions" ? "Sessions" : "Prompts"} per day, a cell per day; arrow keys move between days`}
      // One handler each for every cell: the cell is told by its day.
      onFocus={(event: FocusEvent<SVGSVGElement>) => {
        const day = dayOfEvent(event);
        if (day !== null) onFocusDay(day);
      }}
      onMouseOver={(event: MouseEvent<SVGSVGElement>) => {
        const day = dayOfEvent(event);
        if (day !== null) onPointDay(day);
      }}
      onKeyDown={onKeyDown}
    >
      {months.map((cell) => (
        <text
          key={`m-${cell.day}`}
          className="heatmap__label"
          x={28 + cell.week * (CELL + GAP)}
          y={10}
        >
          {formatMonth(dateOf(cell.day))}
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
          aria-label={labels[index]}
        >
          <title>{labels[index]}</title>
        </rect>
      ))}
    </svg>
  );
});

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
