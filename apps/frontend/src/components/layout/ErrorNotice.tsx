import { useEffect, useState } from "react";
import { TriangleAlert, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { useNoticeStore } from "@/stores/notice";

const FADE_MS = 200;

const useFadingError = () => {
  const error = useNoticeStore((s) => s.error);
  const [shown, setShown] = useState(error);
  if (error && error !== shown) setShown(error);

  useEffect(() => {
    if (error) return;
    const timer = setTimeout(() => setShown(null), FADE_MS);
    return () => clearTimeout(timer);
  }, [error]);

  return { open: error !== null, shown };
};

const CloseButton = () => {
  const clear = useNoticeStore((s) => s.clear);
  return (
    <Button variant="ghost" size="icon" onClick={clear} aria-label="Fermer le message">
      <X />
    </Button>
  );
};

export const ErrorNotice = ({ className }: { className?: string }) => {
  const { open, shown } = useFadingError();

  if (!shown) return null;

  return (
    <div
      className={cn(
        "absolute inset-x-0 top-full mt-3 flex items-center gap-2 rounded-md border border-destructive bg-popover px-4 py-3 text-left font-sans text-sm font-semibold text-destructive transition-opacity duration-200 ease-out starting:opacity-0",
        !open && "opacity-0",
        className,
      )}
      role="alert"
      inert={!open}
    >
      <TriangleAlert className="size-4 shrink-0" />
      <p className="min-w-0 flex-1 wrap-break-word">{shown}</p>
      <CloseButton />
    </div>
  );
};

export const ErrorToast = () => {
  const { open, shown } = useFadingError();
  if (!shown) return null;

  return (
    <div
      role="alert"
      inert={!open}
      className={cn(
        "event-surface fixed top-(--below-navbar) right-[calc(1rem+var(--safe-right))] z-40 flex w-[calc(100%-2rem)] max-w-90 items-center gap-4 py-4 pr-4 pl-6 transition-opacity duration-200 motion-safe:animate-event xl:right-16",
        !open && "opacity-0",
      )}
    >
      <TriangleAlert className="size-7 shrink-0 text-destructive" />
      <div className="min-w-0 flex-1">
        <p className="event-title text-[1.375rem]/6.5 text-destructive">Action échouée</p>
        <p className="font-event-text text-sm wrap-break-word text-muted-foreground">{shown}</p>
      </div>
      <CloseButton />
    </div>
  );
};
