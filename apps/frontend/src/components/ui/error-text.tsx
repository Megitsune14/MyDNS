import type { ReactNode } from "react";
import { TriangleAlert } from "lucide-react";

export const ErrorText = ({ children }: { children: ReactNode }) => (
  <span className="flex items-center gap-1.5 text-xs font-semibold text-destructive transition-[opacity,translate] duration-160 ease-out starting:opacity-0 motion-safe:starting:-translate-y-1">
    <TriangleAlert className="size-4 shrink-0" />
    {children}
  </span>
);
