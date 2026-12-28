import { useEffect, useState } from "react";
import NumberFlow, { useCanAnimate } from "@number-flow/react";
import { ROLL_TIMING, waveDelay } from "@/lib/motion";
import { formatNumber } from "@/lib/utils";

interface RollingCountProps {
  value: number;
  index: number;
  total: number;
}

export const RollingCount = ({ value, index, total }: RollingCountProps) => {
  const canAnimate = useCanAnimate();
  const [started, setStarted] = useState(false);
  const [delay] = useState(() => waveDelay(index / Math.max(1, total - 1)));

  useEffect(() => {
    const timer = setTimeout(() => setStarted(true), delay);
    return () => clearTimeout(timer);
  }, [delay]);

  return (
    <span className="relative shrink-0 text-muted-foreground">
      <span className="invisible">{formatNumber(value)}</span>
      <NumberFlow
        value={started || !canAnimate ? value : 0}
        locales="fr-FR"
        transformTiming={ROLL_TIMING}
        className="absolute top-1/2 right-0 -translate-y-1/2"
      />
    </span>
  );
};
