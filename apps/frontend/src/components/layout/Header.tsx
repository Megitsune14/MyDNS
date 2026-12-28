import { Moon, Sun } from "lucide-react";
import { MobileNav } from "@/components/layout/Sidebar";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SwapText } from "@/components/ui/swap-text";
import { useTheme } from "@/components/ThemeProvider";
import { useLiveStore } from "@/stores/live";

export const Header = () => {
  const { theme, toggle } = useTheme();
  const connected = useLiveStore((s) => s.connected);

  return (
    <header className="sticky top-[calc(1rem+var(--safe-top))] z-50 mx-4 flex h-14 items-center justify-between rounded-lg border border-control/75 bg-background/88 px-4 shadow-(--shadow-navbar) backdrop-blur-[40px] sm:px-6 xl:mx-16">
      <div className="flex items-center gap-2">
        <MobileNav />
        <span className="text-xl font-bold tracking-[-0.02em] text-bright sm:text-2xl">MyDNS</span>
      </div>
      <div className="flex items-center gap-2">
        <Badge variant={connected ? "live" : "outline"} className="select-none">
          <span className="size-1.5 rounded-full bg-current" />
          <span className="max-[22.5rem]:sr-only">
            <SwapText
              value={connected ? "Temps réel actif" : "Hors ligne"}
              options={["Temps réel actif", "Hors ligne"]}
            />
          </span>
        </Badge>
        <Button
          variant="ghost"
          size="icon"
          onClick={(event) => toggle(event.currentTarget)}
          aria-label="Changer de thème"
        >
          {theme === "dark" ? <Sun /> : <Moon />}
        </Button>
      </div>
    </header>
  );
};
