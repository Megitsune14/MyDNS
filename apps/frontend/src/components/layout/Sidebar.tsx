import { useState } from "react";
import { Link, useRouterState, type LinkProps } from "@tanstack/react-router";
import * as Dialog from "@radix-ui/react-dialog";
import {
  LayoutDashboard,
  List,
  BarChart3,
  Shield,
  Scale,
  Monitor,
  Settings,
  Menu,
  X,
  type LucideIcon,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const links: { to: LinkProps["to"]; label: string; icon: LucideIcon }[] = [
  { to: "/", label: "Tableau de bord", icon: LayoutDashboard },
  { to: "/requetes", label: "Requêtes DNS", icon: List },
  { to: "/statistiques", label: "Statistiques", icon: BarChart3 },
  { to: "/listes", label: "Listes de blocage", icon: Shield },
  { to: "/regles", label: "Règles", icon: Scale },
  { to: "/appareils", label: "Appareils", icon: Monitor },
  { to: "/parametres", label: "Paramètres", icon: Settings },
];

const LINK_HEIGHT = "h-10 pointer-coarse:h-11";

const PILL = `${LINK_HEIGHT} pointer-events-none absolute inset-x-0 top-0 -z-10 rounded-md`;

const slideTo = (index: number) => ({
  transform: `translateY(calc(${index} * (100% + 0.25rem)))`,
});

const NavLinks = ({ onNavigate }: { onNavigate?: () => void }) => {
  const pathname = useRouterState({ select: ({ location }) => location.pathname });
  const active = links.findIndex(({ to }) =>
    to === "/" ? pathname === "/" : pathname === to || pathname.startsWith(`${to}/`),
  );

  const [hover, setHover] = useState({ index: 0, shown: false, glides: false });

  return (
    <nav
      className="relative isolate flex flex-1 flex-col gap-1"
      onPointerLeave={() => setHover(({ index }) => ({ index, shown: false, glides: false }))}
    >
      <span
        className={cn(
          PILL,
          "bg-muted/50 duration-150 ease-out",
          hover.glides
            ? "transition-[transform,opacity] motion-reduce:transition-opacity"
            : "transition-opacity",
          !hover.shown && "opacity-0",
        )}
        style={slideTo(hover.index)}
        aria-hidden
      />
      {active >= 0 && (
        <span
          className={cn(
            PILL,
            "bg-muted transition-transform duration-250 ease-[cubic-bezier(0.77,0,0.175,1)] motion-reduce:transition-none",
          )}
          style={slideTo(active)}
          aria-hidden
        />
      )}
      {links.map(({ to, label, icon: Icon }, index) => (
        <Link
          key={to}
          to={to}
          activeOptions={{ exact: to === "/", includeSearch: false }}
          onClick={onNavigate}
          onPointerEnter={({ pointerType }) => {
            if (pointerType === "touch") return;
            setHover(({ shown }) => ({ index, shown: true, glides: shown }));
          }}
          className={`${LINK_HEIGHT} flex focus-ring items-center gap-3 rounded-md px-3 text-sm font-semibold transition-colors duration-150 ease-[ease] active:bg-muted/50`}
          activeProps={{
            className: "text-bright",
          }}
          inactiveProps={{
            className: "text-foreground/80 hover:text-foreground",
          }}
        >
          <Icon className="size-4" />
          {label}
        </Link>
      ))}
    </nav>
  );
};

export const Sidebar = () => {
  return (
    <aside className="sticky top-(--below-navbar) ml-4 hidden w-60 shrink-0 self-start rounded-lg border bg-card/90 p-3 shadow-(--shadow-card) lg:block xl:ml-16">
      <NavLinks />
    </aside>
  );
};

export const MobileNav = () => {
  const [open, setOpen] = useState(false);
  return (
    <Dialog.Root open={open} onOpenChange={setOpen}>
      <Dialog.Trigger asChild>
        <Button variant="ghost" size="icon" className="-ml-2 lg:hidden" aria-label="Ouvrir le menu">
          <Menu />
        </Button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-background/80 duration-300 ease-drawer data-[state=open]:animate-in data-[state=open]:fade-in data-[state=closed]:animate-out data-[state=closed]:fade-out data-[state=closed]:duration-200 lg:hidden" />
        <Dialog.Content
          aria-describedby={undefined}
          className="fixed top-[calc(1rem+var(--safe-top))] bottom-[calc(1rem+var(--safe-bottom))] left-[calc(1rem+var(--safe-left))] z-50 flex w-72 max-w-[85vw] flex-col gap-4 overflow-y-auto overscroll-contain rounded-lg border bg-popover p-4 duration-300 ease-drawer data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:duration-200 motion-safe:data-[state=open]:slide-in-from-left motion-safe:data-[state=closed]:slide-out-to-left motion-reduce:data-[state=open]:fade-in motion-reduce:data-[state=closed]:fade-out lg:hidden"
        >
          <Dialog.Title className="px-3 text-xl font-bold">Navigation</Dialog.Title>
          <NavLinks onNavigate={() => setOpen(false)} />
          <Dialog.Close asChild>
            <Button
              variant="ghost"
              size="icon"
              className="absolute top-3.5 right-4 pointer-coarse:top-2"
              aria-label="Fermer le menu"
            >
              <X />
            </Button>
          </Dialog.Close>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
};
