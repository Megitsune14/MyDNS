import { barY, defineChart, group } from "@tanstack/charts";
import { scaleBand } from "@tanstack/charts/scales/band";
import type { TimelinePoint } from "@mydns/shared";
import { TimelineChart } from "@/components/charts/TimelineChart";
import {
  countScale,
  groupLongPeriodByDay,
  hourAxis,
  hoverByHour,
  revealAfter,
  toRows,
} from "@/components/charts/timeline";
import { waveDelay } from "@/lib/motion";

const reveal = revealAfter(({ datum }) => waveDelay(datum?.position ?? 0));

const defineTraffic = (timeline: TimelinePoint[]) =>
  defineChart({
    marks: [
      barY(toRows(timeline), {
        x: "hour",
        y: "value",
        z: "series",
        fill: (row) => row.color,
        layout: group(),
        radius: { end: 4 },
        motion: reveal,
      }),
    ],
    scales: {
      x: { scale: () => scaleBand().padding(0.2), axis: hourAxis(timeline) },
      y: countScale,
    },
    ...hoverByHour(timeline),
  });

export const TrafficChart = ({ timeline }: { timeline: TimelinePoint[] }) => (
  <TimelineChart definition={defineTraffic(groupLongPeriodByDay(timeline))} height={320} />
);
