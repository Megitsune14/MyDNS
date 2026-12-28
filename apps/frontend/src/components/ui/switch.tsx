import * as React from "react";
import * as SwitchPrimitives from "@radix-ui/react-switch";
import { cn } from "@/lib/utils";

const Switch = ({ className, ...props }: React.ComponentProps<typeof SwitchPrimitives.Root>) => {
  return (
    <SwitchPrimitives.Root
      className={cn(
        "focus-ring hit-area peer inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border border-control px-0.75 transition-colors not-disabled:active:border-bright disabled:cursor-not-allowed disabled:opacity-45 data-[state=checked]:bg-control [--hit-y:9px] pointer-coarse:[--hit-y:11px]",
        className,
      )}
      {...props}
    >
      <SwitchPrimitives.Thumb className="pointer-events-none block size-4 rounded-full bg-control transition-[translate,background-color] data-[state=checked]:translate-x-5 data-[state=checked]:bg-primary-foreground" />
    </SwitchPrimitives.Root>
  );
};

export { Switch };
