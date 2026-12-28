import { areaY, defineChart, lineY } from "@tanstack/charts";
import { d3Curve } from "@tanstack/charts/d3/shape";
import { scalePoint } from "@tanstack/charts/scales/point";
import { curveMonotoneX } from "d3-shape";
import type { TimelinePoint } from "@mydns/shared";
import { TimelineChart } from "@/components/charts/TimelineChart";
import {
  SERIES,
  countScale,
  hourAxis,
  hoverByHour,
  revealAfter,
  toRows,
} from "@/components/charts/timeline";

const SERIES_GAP_MS = 80;

const curve = d3Curve(curveMonotoneX);

const defineActivity = (timeline: TimelinePoint[]) => {
  const rows = toRows(timeline);
  const layers = SERIES.map(({ name, color }, index) => ({
    rows: rows.filter(({ series }) => series === name),
    color,
    shape: {
      x: "hour",
      z: "series",
      curve,
      motion: revealAfter(() => index * SERIES_GAP_MS),
    } as const,
  }));
  return defineChart({
    marks: layers.flatMap(({ rows: data, color, shape }) => [
      areaY(data, { ...shape, y1: 0, y2: "value", fill: color, fillOpacity: 0.3 }),
      lineY(data, { ...shape, y: "value", stroke: color, strokeWidth: 1.5 }),
    ]),
    scales: {
      x: { scale: () => scalePoint(), axis: hourAxis(timeline) },
      y: countScale,
    },
    ...hoverByHour(timeline),
  });
};

export const ActivityChart = ({ timeline }: { timeline: TimelinePoint[] }) => (
  <TimelineChart definition={defineActivity(timeline)} height={320} />
);
