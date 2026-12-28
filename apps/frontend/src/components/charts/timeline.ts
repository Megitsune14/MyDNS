import type { ChartMotionContext, ChartPoint } from "@tanstack/charts";
import { scaleLinear } from "@tanstack/charts/scales/linear";
import { tooltip } from "@tanstack/charts/tooltip";
import type { TimelinePoint } from "@mydns/shared";
import { REVEAL_MS, easeOut } from "@/lib/motion";
import { formatNumber } from "@/lib/utils";

const DAY_MS = 86_400_000;
const LONGEST_HOURLY_MS = 8 * DAY_MS;

export const SERIES = [
  { field: "total", name: "Total", color: "var(--violet-control)" },
  { field: "blocked", name: "Bloquées", color: "var(--violet-bright)" },
] as const;

export interface TimelineRow {
  hour: string;
  series: string;
  color: string;
  value: number;
  position: number;
}

const duration = (timeline: TimelinePoint[]): number => {
  const first = timeline.at(0);
  const last = timeline.at(-1);
  return first && last ? new Date(last.hour).getTime() - new Date(first.hour).getTime() : 0;
};

const startOfDay = (hour: string): string => {
  const day = new Date(hour);
  day.setHours(0, 0, 0, 0);
  return day.toISOString();
};

export const groupLongPeriodByDay = (timeline: TimelinePoint[]): TimelinePoint[] => {
  if (duration(timeline) <= LONGEST_HOURLY_MS) return timeline;
  const days = new Map<string, TimelinePoint>();
  for (const { hour, total, blocked } of timeline) {
    const day = startOfDay(hour);
    const sum = days.get(day);
    days.set(day, {
      hour: day,
      total: total + (sum?.total ?? 0),
      blocked: blocked + (sum?.blocked ?? 0),
    });
  }
  return [...days.values()];
};

const labelFormat = (timeline: TimelinePoint[]): Intl.DateTimeFormatOptions => {
  const daily = timeline.length > 1 && timeline.every(({ hour }) => hour === startOfDay(hour));
  if (daily) return { day: "2-digit", month: "2-digit" };
  if (duration(timeline) > DAY_MS) return { day: "2-digit", hour: "2-digit" };
  return { hour: "2-digit", minute: "2-digit" };
};

export const toRows = (timeline: TimelinePoint[]): TimelineRow[] =>
  timeline.flatMap((point, index) =>
    SERIES.map(({ field, name, color }) => ({
      hour: point.hour,
      series: name,
      color,
      value: point[field],
      position: index / Math.max(1, timeline.length - 1),
    })),
  );

const hourFormatter = (timeline: TimelinePoint[]): ((hour: string) => string) => {
  const format = new Intl.DateTimeFormat("fr-FR", labelFormat(timeline));
  return (hour) => format.format(new Date(hour));
};

export const revealAfter =
  (delay: (context: ChartMotionContext<TimelineRow>) => number) =>
  (context: ChartMotionContext<TimelineRow>) =>
    context.phase === "enter"
      ? {
          delay: delay(context),
          transition: { type: "tween", duration: REVEAL_MS, easing: easeOut } as const,
        }
      : undefined;

export const hourAxis = (timeline: TimelinePoint[]) =>
  ({
    line: false,
    ticks: { format: hourFormatter(timeline), size: 0, padding: 8 },
    tickLabels: { opacity: 1, thin: { minGap: 16, priority: "ends" } },
    motion: false,
  }) as const;

const formatWholeCount = (count: number): string =>
  Number.isInteger(count) ? formatNumber(count) : "";

export const countScale = {
  scale: scaleLinear,
  nice: true,
  grid: { stroke: "var(--violet-line)", strokeOpacity: 1, strokeDasharray: "3 3" },
  axis: {
    line: false,
    ticks: { count: 5, format: formatWholeCount, size: 0, padding: 8 },
    tickLabels: { opacity: 1 },
  },
} as const;

export const hoverByHour = (timeline: TimelinePoint[]) => {
  const formatHour = hourFormatter(timeline);
  return {
    focus: "group-x",
    maxFocusDistance: Number.POSITIVE_INFINITY,
    tooltip: {
      use: tooltip,
      motion: false,
      content: (points: readonly ChartPoint<TimelineRow, string, number>[]) => ({
        title: points[0] && formatHour(points[0].datum.hour),
        rows: SERIES.flatMap(({ name, color }) => {
          const point = points.find(({ datum }) => datum.series === name);
          return point ? [{ label: name, value: formatNumber(point.datum.value), color }] : [];
        }),
      }),
    },
  } as const;
};
