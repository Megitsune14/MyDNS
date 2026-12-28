import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const badgeVariants = cva(
  "inline-flex h-6.5 items-center gap-1.5 rounded-full px-2.5 text-xs font-semibold whitespace-nowrap [&_svg]:size-3 [&_svg]:shrink-0",
  {
    variants: {
      variant: {
        soft: "bg-muted text-foreground",
        outline: "text-bright inset-ring inset-ring-control",
        live: "bg-live text-primary-foreground",
        danger: "text-destructive inset-ring inset-ring-destructive",
      },
    },
    defaultVariants: { variant: "soft" },
  },
);

const Badge = ({
  className,
  variant,
  ...props
}: React.ComponentProps<"span"> & VariantProps<typeof badgeVariants>) => {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />;
};

export { Badge, badgeVariants };
