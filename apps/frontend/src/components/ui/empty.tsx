import type { ComponentProps, ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";

interface EmptyProps extends Omit<ComponentProps<"div">, "title"> {
  icon: LucideIcon;
  title: string;
  children?: ReactNode;
  action?: ReactNode;
}

const Empty = ({ icon: Icon, title, children, action, className, ...props }: EmptyProps) => (
  <div
    className={cn(
      "flex min-w-0 flex-col items-center justify-center gap-4 p-4 text-center text-balance",
      className,
    )}
    {...props}
  >
    <div className="flex max-w-sm flex-col items-center gap-1">
      <span className="mb-2 grid size-12 place-items-center rounded-md bg-muted text-bright">
        <Icon className="size-6" aria-hidden />
      </span>
      <p className="font-bold">{title}</p>
      {children && <p className="text-sm text-muted-foreground">{children}</p>}
    </div>
    {action}
  </div>
);

export { Empty };
