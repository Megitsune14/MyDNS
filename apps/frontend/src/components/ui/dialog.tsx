import * as React from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { ErrorNotice } from "@/components/layout/ErrorNotice";
import { isTouchFirst } from "@/lib/touch";
import { cn } from "@/lib/utils";

const Dialog = DialogPrimitive.Root;
const DialogTrigger = DialogPrimitive.Trigger;
const DialogClose = DialogPrimitive.Close;

const DialogContent = ({
  className,
  children,
  ...props
}: React.ComponentProps<typeof DialogPrimitive.Content>) => {
  return (
    <DialogPrimitive.Portal>
      <DialogPrimitive.Overlay className="fixed inset-0 z-50 bg-background/80 duration-200 ease-out data-[state=open]:animate-in data-[state=open]:fade-in data-[state=closed]:animate-out data-[state=closed]:fade-out data-[state=closed]:duration-150" />
      <DialogPrimitive.Content
        onOpenAutoFocus={(event) => {
          if (!isTouchFirst() || !(event.currentTarget instanceof HTMLElement)) return;
          event.preventDefault();
          event.currentTarget.focus();
        }}
        className={cn(
          "fixed top-1/2 left-1/2 z-50 flex max-h-[calc(100dvh-2rem-var(--safe-top)-var(--safe-bottom))] flex-col w-[calc(100%-2rem)] max-w-lg -translate-x-1/2 -translate-y-1/2 rounded-lg border border-border bg-popover text-foreground shadow-(--shadow-card) outline-none duration-200 ease-out data-[state=open]:animate-in data-[state=open]:fade-in data-[state=closed]:animate-out data-[state=closed]:fade-out data-[state=closed]:duration-150 motion-safe:data-[state=open]:zoom-in-96 motion-safe:data-[state=closed]:zoom-out-96 max-sm:top-[calc(1rem+var(--safe-top))] max-sm:translate-y-0",
          className,
        )}
        {...props}
      >
        <div className="min-h-0 overflow-y-auto overscroll-contain p-6">{children}</div>
        <ErrorNotice className="max-sm:static max-sm:m-3 max-sm:mt-0 max-sm:shrink-0" />
      </DialogPrimitive.Content>
    </DialogPrimitive.Portal>
  );
};

const DialogTitle = ({
  className,
  ...props
}: React.ComponentProps<typeof DialogPrimitive.Title>) => {
  return <DialogPrimitive.Title className={cn("text-xl font-bold", className)} {...props} />;
};

const DialogDescription = ({
  className,
  ...props
}: React.ComponentProps<typeof DialogPrimitive.Description>) => {
  return (
    <DialogPrimitive.Description
      className={cn("mt-3 text-sm text-muted-foreground", className)}
      {...props}
    />
  );
};

export { Dialog, DialogTrigger, DialogClose, DialogContent, DialogTitle, DialogDescription };
