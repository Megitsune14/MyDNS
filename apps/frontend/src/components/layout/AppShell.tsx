import { useEffect } from "react";
import { Outlet } from "@tanstack/react-router";
import { connectLiveWs } from "@/stores/live";
import { Header } from "./Header";
import { ErrorToast } from "./ErrorNotice";
import { Sidebar } from "./Sidebar";

export const AppShell = () => {
  useEffect(() => connectLiveWs(), []);

  return (
    <div className="flex min-h-svh w-full flex-col pt-(--safe-top) pr-(--safe-right) pl-(--safe-left)">
      <Header />
      <ErrorToast />
      <div className="mt-4 flex w-full flex-1">
        <Sidebar />
        <main className="w-full min-w-0 flex-1 px-4 pt-4 pb-[calc(3rem+var(--safe-bottom))] lg:pl-6 xl:pr-16 xl:pl-8">
          <Outlet />
        </main>
      </div>
    </div>
  );
};
