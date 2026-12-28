import { createRouter, Navigate } from "@tanstack/react-router";
import { LoadError } from "@/components/LoadErrorBoundary";
import { routeTree } from "@/routeTree.gen";

export const router = createRouter({
  routeTree,
  defaultPreload: "intent",
  defaultPendingComponent: () => <p className="text-muted-foreground">Chargement…</p>,
  defaultErrorComponent: LoadError,
  defaultNotFoundComponent: () => <Navigate to="/" replace />,
  scrollRestoration: true,
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
