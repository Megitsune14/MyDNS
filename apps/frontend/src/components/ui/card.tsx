import * as React from "react";
import { cn } from "@/lib/utils";

const Card = ({ className, ...props }: React.ComponentProps<"div">) => {
  return (
    <div
      className={cn(
        "flex flex-col gap-4 overflow-hidden rounded-lg border border-border bg-card/90 text-foreground shadow-(--shadow-card)",
        className,
      )}
      {...props}
    />
  );
};

const CardHeader = ({ className, ...props }: React.ComponentProps<"div">) => {
  return <div className={cn("flex flex-col gap-1.5 px-6 pt-6", className)} {...props} />;
};

const CardTitle = ({ className, ...props }: React.ComponentProps<"div">) => {
  return <div className={cn("text-xl font-bold", className)} {...props} />;
};

const CardDescription = ({ className, ...props }: React.ComponentProps<"div">) => {
  return <div className={cn("text-muted-foreground text-sm", className)} {...props} />;
};

const CardContent = ({ className, ...props }: React.ComponentProps<"div">) => {
  return <div className={cn("px-6 pb-6", className)} {...props} />;
};

export { Card, CardHeader, CardTitle, CardDescription, CardContent };
