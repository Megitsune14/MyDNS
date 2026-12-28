import * as React from "react";
import { cn } from "@/lib/utils";

const Input = ({ className, type, ...props }: React.ComponentProps<"input">) => {
  return (
    <input
      type={type}
      className={cn(
        "flex h-10 w-full rounded-md border border-control bg-card px-3 text-base transition-colors placeholder:text-muted-foreground focus-ring disabled:cursor-not-allowed disabled:opacity-45 aria-invalid:border-destructive pointer-coarse:h-11",
        className,
      )}
      {...props}
    />
  );
};

export { Input };
