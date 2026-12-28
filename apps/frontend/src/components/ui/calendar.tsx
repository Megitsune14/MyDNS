import type { ComponentProps } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { DayPicker } from "react-day-picker";
import { fr } from "react-day-picker/locale";
import { cn } from "@/lib/utils";

const NAV_BUTTON =
  "focus-ring grid size-10 cursor-pointer place-items-center rounded-sm transition-colors hover:bg-muted active:bg-muted aria-disabled:cursor-not-allowed aria-disabled:opacity-45 pointer-coarse:size-11";
const DAY_WIDTH = "w-10 max-sm:w-full! pointer-coarse:w-11";
const RANGE_END = "bg-muted [&>button]:bg-primary! [&>button]:text-primary-foreground";

const Arrow = ({ orientation }: { orientation?: "up" | "down" | "left" | "right" }) => {
  const Icon = orientation === "left" ? ChevronLeft : ChevronRight;
  return <Icon className="size-4" />;
};

const Calendar = ({ className, ...props }: ComponentProps<typeof DayPicker>) => (
  <DayPicker
    locale={fr}
    className={cn("w-fit", className)}
    classNames={{
      months: "relative flex flex-col gap-4 min-[45rem]:flex-row min-[45rem]:gap-6",
      month: "flex flex-col gap-3",
      nav: "absolute inset-x-0 top-0 flex justify-between",
      button_previous: NAV_BUTTON,
      button_next: NAV_BUTTON,
      month_caption:
        "flex h-10 items-center justify-center text-sm font-bold first-letter:uppercase pointer-coarse:h-11",
      month_grid: "border-collapse max-sm:w-full max-sm:table-fixed",
      weekday: cn(DAY_WIDTH, "h-9 text-xs font-medium text-muted-foreground"),
      day: "p-0 py-0.5",
      day_button: cn(
        DAY_WIDTH,
        "focus-ring h-10 cursor-pointer rounded-sm text-sm transition-colors hover:bg-muted active:bg-muted disabled:cursor-not-allowed pointer-coarse:h-11",
      ),
      today: "font-bold text-bright",
      outside: "invisible",
      disabled: "opacity-45",
      range_start: cn(RANGE_END, "rounded-l-sm"),
      range_middle: "bg-muted [&>button]:rounded-none",
      range_end: cn(RANGE_END, "rounded-r-sm"),
      hidden: "invisible",
    }}
    components={{ Chevron: Arrow }}
    {...props}
  />
);

export { Calendar };
