import * as React from "react";
import { cn } from "@/lib/utils";

const Skeleton = ({ className, ...props }: React.ComponentProps<"span">) => {
  return (
    <span
      className={cn("block animate-pulse rounded-md bg-muted", className)}
      aria-hidden
      {...props}
    />
  );
};

const SkeletonRows = ({ count, className }: { count: number; className: string }) => {
  return Array.from({ length: count }, (_, i) => (
    <div key={i} className={cn("flex items-center", className)} aria-hidden>
      <Skeleton className="h-3 w-2/5" />
    </div>
  ));
};

export { Skeleton, SkeletonRows };
