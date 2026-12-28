import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

const InputGroup = ({ className, ...props }: ComponentProps<"div">) => (
  <div
    className={cn(
      "flex h-10 min-w-0 items-center gap-1 [&>div]:min-w-0 [&>div]:flex-1 rounded-md border border-control bg-card pr-1 transition-colors has-[input:focus-visible]:outline-2 has-[input:focus-visible]:outline-offset-2 has-[input:focus-visible]:outline-(--focus-ring) pointer-coarse:h-11 pointer-coarse:pr-0",
      className,
    )}
    {...props}
  />
);

const INPUT_GROUP_INPUT =
  "h-9 min-w-0 flex-1 border-0 bg-transparent px-3 text-base text-ellipsis outline-none! placeholder:text-muted-foreground pointer-coarse:h-10";

export { InputGroup, INPUT_GROUP_INPUT };
