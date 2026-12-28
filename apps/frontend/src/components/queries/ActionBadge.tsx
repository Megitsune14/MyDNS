import type { ComponentProps } from "react";
import type { QueryAction } from "@mydns/shared";
import { Ban, Check, Zap, type LucideIcon } from "lucide-react";
import { Badge } from "@/components/ui/badge";

const ACTIONS: Record<
  QueryAction,
  { label: string; icon: LucideIcon; variant: ComponentProps<typeof Badge>["variant"] }
> = {
  allowed: { label: "Autorisé", icon: Check, variant: "soft" },
  blocked: { label: "Bloqué", icon: Ban, variant: "danger" },
  cached: { label: "Cache", icon: Zap, variant: "outline" },
};

export const ActionBadge = ({ action }: { action: QueryAction }) => {
  const { label, icon: Icon, variant } = ACTIONS[action];
  return (
    <Badge variant={variant}>
      <Icon />
      {label}
    </Badge>
  );
};
