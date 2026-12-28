import * as React from "react";
import { cn } from "@/lib/utils";

const Label = ({ className, htmlFor, ...props }: React.ComponentProps<"label">) => {
  return (
    <label htmlFor={htmlFor} className={cn("block text-sm font-semibold", className)} {...props} />
  );
};

export { Label };
