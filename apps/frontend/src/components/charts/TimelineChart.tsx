import type { ChartTextMeasurer, DomChartDefinition } from "@tanstack/charts";
import { motion } from "@tanstack/charts/motion";
import { Chart } from "@tanstack/charts/react/core";
import { SERIES, type TimelineRow } from "@/components/charts/timeline";
import { easeOut } from "@/lib/motion";

const renderer = motion({
  transition: { type: "tween", duration: 250, easing: easeOut },
});

const canvas = document.createElement("canvas").getContext("2d");

const measureOnceForAllFonts: ChartTextMeasurer = (text, options) => {
  const size = options.fontSize * options.fontScale;
  if (canvas) canvas.font = `${options.fontWeight ?? 400} ${size}px ${options.fontFamily}`;
  const width = canvas?.measureText(text).width ?? text.length * size * 0.6;
  const x = { start: 0, middle: -width / 2, end: -width }[options.anchor];
  const y = { auto: -size * 0.8, middle: -size / 2, hanging: 0 }[options.baseline];
  return { x, y, width, height: size };
};

const LEGEND_HEIGHT = 28;

interface TimelineChartProps {
  definition: DomChartDefinition<TimelineRow, string, number>;
  height: number;
}

export const TimelineChart = ({ definition, height }: TimelineChartProps) => (
  <>
    <ul
      className="flex items-start gap-4 text-xs text-muted-foreground"
      style={{ height: LEGEND_HEIGHT }}
    >
      {SERIES.map(({ name, color }) => (
        <li key={name} className="flex items-center gap-1.5">
          <span className="size-2 rounded-full" style={{ backgroundColor: color }} aria-hidden />
          {name}
        </li>
      ))}
    </ul>
    <Chart
      renderer={renderer}
      measureText={measureOnceForAllFonts}
      definition={definition}
      height={height - LEGEND_HEIGHT}
      ariaLabel="Requêtes DNS, total et bloquées"
      className="motion-reduce:animate-in motion-reduce:fade-in"
    />
  </>
);
