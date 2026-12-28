import { createFileRoute, redirect } from "@tanstack/react-router";
import { AppShell } from "@/components/layout/AppShell";
import { getToken } from "@/api/http";

export const Route = createFileRoute("/_app")({
  codeSplitGroupings: [],
  beforeLoad: () => {
    if (!getToken()) throw redirect({ to: "/login", replace: true });
  },
  component: AppShell,
});
