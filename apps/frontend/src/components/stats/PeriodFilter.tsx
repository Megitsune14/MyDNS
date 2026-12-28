import { useState } from "react";
import { CalendarDays } from "lucide-react";
import type { DateRange } from "react-day-picker";
import { Button } from "@/components/ui/button";
import { Calendar } from "@/components/ui/calendar";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { TabsList, TabsTrigger } from "@/components/ui/tabs";
import type { StatsPeriod } from "@/api/stats";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { cn } from "@/lib/utils";

export interface Days {
  from: Date;
  to: Date;
}

const PERIODS: readonly { value: StatsPeriod; label: string }[] = [
  { value: "24h", label: "24 heures" },
  { value: "7d", label: "7 jours" },
  { value: "30d", label: "30 jours" },
  { value: "90d", label: "90 jours" },
];

const dayFormatter = new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "short" });

const formatDays = ({ from, to }: Days): string => dayFormatter.formatRange(from, to);

interface PeriodFilterProps {
  days: Days | null;
  onDaysChange: (days: Days) => void;
}

export const PeriodFilter = ({ days, onDaysChange }: PeriodFilterProps) => {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<DateRange | undefined>();
  const wide = useMediaQuery("(width >= 45rem)");
  const [today, setToday] = useState(() => new Date());
  const chosen = draft?.from && { from: draft.from, to: draft.to ?? draft.from };

  const handleOpenChange = (next: boolean) => {
    if (next) {
      setDraft(days ?? undefined);
      setToday(new Date());
    }
    setOpen(next);
  };

  return (
    <div className="flex flex-wrap items-center gap-3">
      <TabsList>
        {PERIODS.map(({ value, label }) => (
          <TabsTrigger key={value} value={value} className="max-[22.5rem]:text-xs">
            {label}
          </TabsTrigger>
        ))}
      </TabsList>
      <Popover open={open} onOpenChange={handleOpenChange}>
        <PopoverTrigger asChild>
          <Button
            variant="outline"
            className={cn("h-12 max-sm:w-full", days && "bg-muted text-bright")}
          >
            <CalendarDays /> {days ? formatDays(days) : "Personnalisé"}
          </Button>
        </PopoverTrigger>
        <PopoverContent aria-label="Choisir une période" className="max-sm:w-[calc(100vw-2rem)]">
          <Calendar
            mode="range"
            className="p-4 max-sm:w-full max-sm:p-3"
            numberOfMonths={wide ? 2 : 1}
            defaultMonth={
              days?.from ?? new Date(today.getFullYear(), today.getMonth() - (wide ? 1 : 0))
            }
            endMonth={today}
            disabled={{ after: today }}
            selected={draft}
            onSelect={setDraft}
          />
          <div className="flex items-center justify-between sticky bottom-0 gap-4 border-t bg-popover px-4 py-3">
            <p className="text-sm text-muted-foreground" aria-live="polite">
              {chosen ? formatDays(chosen) : "Choisissez un début et une fin"}
            </p>
            <Button
              disabled={!chosen}
              onClick={() => {
                if (chosen) onDaysChange(chosen);
                setOpen(false);
              }}
            >
              Appliquer
            </Button>
          </div>
        </PopoverContent>
      </Popover>
    </div>
  );
};
