import { ArrowDown, ArrowUp, ArrowUpDown } from "lucide-react";
import type { LogOrder, LogSort } from "@/api/queryLog";
import { cn } from "@/lib/utils";

const FIRST_DIRECTION = {
  timestamp: "desc",
  domain: "asc",
  responseTimeMs: "desc",
} as const satisfies Record<LogSort, LogOrder["direction"]>;

const DIRECTIONS = {
  asc: { icon: ArrowUp, label: "tri croissant", opposite: "desc" },
  desc: { icon: ArrowDown, label: "tri décroissant", opposite: "asc" },
} as const;

interface SortButtonProps {
  column: LogSort;
  label: string;
  order: LogOrder;
  onChange: (order: LogOrder) => void;
}

export const SortButton = ({ column, label, order, onChange }: SortButtonProps) => {
  const current = order.sort === column ? DIRECTIONS[order.direction] : undefined;
  const Icon = current?.icon ?? ArrowUpDown;

  return (
    <button
      type="button"
      className={cn(
        "focus-ring hit-area group -my-1 inline-flex cursor-pointer items-center gap-1 justify-self-start rounded-sm py-1 transition-colors hover:text-foreground active:text-foreground [--hit-y:7px] pointer-coarse:[--hit-y:9px]",
        current && "text-bright",
      )}
      onClick={() =>
        onChange({ sort: column, direction: current?.opposite ?? FIRST_DIRECTION[column] })
      }
    >
      {label}
      <Icon className={cn("size-3.5", !current && "opacity-45")} aria-hidden />
      {current && <span className="sr-only">, {current.label}</span>}
    </button>
  );
};
