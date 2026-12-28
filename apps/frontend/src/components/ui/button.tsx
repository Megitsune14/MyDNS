import * as React from "react";
import { Slot } from "@radix-ui/react-slot";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const buttonVariants = cva(
  "focus-ring inline-flex h-10 shrink-0 cursor-pointer items-center justify-center gap-2 rounded-md border border-transparent px-4 text-sm font-bold whitespace-nowrap transition-[background-color,border-color,box-shadow,scale] duration-160 ease-out disabled:cursor-not-allowed disabled:opacity-45 pointer-coarse:h-11 [&_svg]:pointer-events-none [&_svg:not([class*='size-'])]:size-4",
  {
    variants: {
      variant: {
        default:
          "bg-primary text-primary-foreground enabled:hover:bg-primary-hover enabled:hover:shadow-(--glow-violet) enabled:active:bg-primary-hover",
        destructive:
          "border-destructive text-destructive enabled:hover:bg-destructive/8 enabled:active:bg-destructive/8",
        outline: "border-control enabled:hover:bg-muted enabled:active:bg-muted",
        ghost: "text-bright not-disabled:hover:bg-muted not-disabled:active:bg-muted",
      },
      size: {
        default:
          "motion-safe:enabled:hover:scale-[1.03] motion-safe:enabled:active:scale-[0.97] [&_svg:first-child]:-ml-0.5",
        icon: "hit-area size-8 rounded-sm px-0 text-foreground [--hit-x:5px] [--hit-y:5px] motion-safe:not-disabled:active:scale-[0.97] pointer-coarse:size-11 pointer-coarse:[--hit-x:0px] pointer-coarse:[--hit-y:0px]",
      },
    },
    defaultVariants: { variant: "default", size: "default" },
  },
);

type ButtonProps = React.ComponentProps<"button"> &
  Omit<VariantProps<typeof buttonVariants>, "size"> & { asChild?: boolean } & (
    | { size: "icon"; "aria-label": string }
    | { size?: Exclude<VariantProps<typeof buttonVariants>["size"], "icon"> }
  );

const Button = ({ className, variant, size, asChild = false, ...props }: ButtonProps) => {
  const Comp = asChild ? Slot : "button";
  return <Comp className={cn(buttonVariants({ variant, size, className }))} {...props} />;
};

export { Button, buttonVariants };
