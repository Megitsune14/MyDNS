import { useEffect, useState, type ReactNode } from "react";
import { Check } from "lucide-react";
import { cn } from "@/lib/utils";

const CONFIRM_MS = 1600;

const LAYER =
  "col-start-1 row-start-1 inline-flex items-center justify-center gap-2 transition-[opacity,filter,translate] duration-200 ease-out";

export const ConfirmLabel = ({
  succeededAt,
  done,
  children,
}: {
  succeededAt: number;
  done: string;
  children: ReactNode;
}) => {
  const [seen, setSeen] = useState(0);
  const confirming = succeededAt > seen;

  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setSeen(succeededAt), CONFIRM_MS);
    return () => clearTimeout(timer);
  }, [confirming, succeededAt]);

  return (
    <span className="inline-grid">
      <span
        className={cn(LAYER, confirming && "opacity-0 blur-[2px] motion-safe:-translate-y-1")}
        aria-hidden={confirming}
      >
        {children}
      </span>
      <span
        className={cn(LAYER, !confirming && "opacity-0 blur-[2px] motion-safe:translate-y-1")}
        aria-hidden={!confirming}
      >
        <Check className="size-4" /> {done}
      </span>
    </span>
  );
};
