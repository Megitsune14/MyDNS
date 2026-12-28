import { useRef, type ReactNode } from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { Check, X } from "lucide-react";
import { ErrorNotice } from "@/components/layout/ErrorNotice";
import { cn } from "@/lib/utils";

interface DangerDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  trigger: ReactNode;
  title: string;
  children: ReactNode;
  acceptLabel: string;
  declineLabel: string;
  onAccept: () => void;
  pending: boolean;
}

const ACTION =
  "group focus-ring flex min-w-22 cursor-pointer flex-col items-center gap-2 rounded-sm p-1 font-event-text text-base/5 font-bold tracking-[0.06em] uppercase disabled:cursor-not-allowed disabled:opacity-45";
const ROUND =
  "grid size-12 place-items-center rounded-full border-2 transition-[background-color,scale] duration-150 ease-out motion-safe:group-enabled:group-active:scale-[0.97] [&_svg]:size-5.5 [&_svg]:stroke-3";

export const DangerDialog = ({
  open,
  onOpenChange,
  trigger,
  title,
  children,
  acceptLabel,
  declineLabel,
  onAccept,
  pending,
}: DangerDialogProps) => {
  const declineRef = useRef<HTMLButtonElement>(null);

  return (
    <DialogPrimitive.Root open={open} onOpenChange={onOpenChange}>
      <DialogPrimitive.Trigger asChild>{trigger}</DialogPrimitive.Trigger>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-50 bg-background/80 duration-200 ease-out data-[state=open]:animate-in data-[state=open]:fade-in data-[state=closed]:animate-out data-[state=closed]:fade-out data-[state=closed]:duration-150" />
        <DialogPrimitive.Content
          role="alertdialog"
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            declineRef.current?.focus();
          }}
          className="event-surface motion-safe:data-[state=open]:animate-event data-[state=closed]:animate-out data-[state=closed]:fade-out data-[state=closed]:duration-150 fixed top-1/2 left-1/2 z-50 w-[calc(100%-2rem)] max-w-100 -translate-x-1/2 -translate-y-1/2 text-foreground outline-none drop-shadow-[0_16px_40px_color-mix(in_srgb,var(--violet)_30%,transparent)]"
        >
          <DialogPrimitive.Title className="event-title border-b px-6 py-4 text-center text-destructive">
            {title}
          </DialogPrimitive.Title>
          <div className="mx-px bg-card p-6 text-center font-event-text">
            <ErrorNotice />
            <DialogPrimitive.Description>{children}</DialogPrimitive.Description>
          </div>
          <div className="flex justify-evenly px-6 pt-4 pb-6">
            <button type="button" className={ACTION} disabled={pending} onClick={onAccept}>
              <span
                className={cn(
                  ROUND,
                  "border-destructive bg-destructive text-primary-foreground group-enabled:group-hover:bg-destructive/85 group-enabled:group-active:bg-destructive/85",
                )}
              >
                <Check />
              </span>
              {acceptLabel}
            </button>
            <DialogPrimitive.Close ref={declineRef} className={ACTION}>
              <span
                className={cn(ROUND, "border-control group-hover:bg-muted group-active:bg-muted")}
              >
                <X />
              </span>
              {declineLabel}
            </DialogPrimitive.Close>
          </div>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
};
