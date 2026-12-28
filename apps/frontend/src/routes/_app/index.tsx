import { Suspense } from "react";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { Activity, Ban, ChartLine, Shield, ShieldCheck, Users } from "lucide-react";
import { LoadError, LoadErrorBoundary } from "@/components/LoadErrorBoundary";
import { StatCard } from "@/components/dashboard/StatCard";
import { QueryFeed } from "@/components/dashboard/QueryFeed";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Empty } from "@/components/ui/empty";
import { RollingCount } from "@/components/ui/rolling-count";
import { Skeleton, SkeletonRows } from "@/components/ui/skeleton";
import { statsOverviewQuery, statsTimelineQuery, topBlockedQuery } from "@/api/stats";
import { ActivityChart, prefetchChart } from "@/lib/charts";

const TOP_LIMIT = 10;

const DashboardPage = () => {
  const { data: overview, isError: overviewFailed } = useQuery(statsOverviewQuery);
  const { data: timeline, isError: timelineFailed } = useQuery(
    statsTimelineQuery({ period: "24h" }),
  );
  const { data: topBlocked, isError: topBlockedFailed } = useQuery(topBlockedQuery(TOP_LIMIT));

  return (
    <div className="w-full space-y-6">
      <div data-sky-quiet>
        <h1 className="text-3xl font-bold">Tableau de bord</h1>
        <p className="text-muted-foreground">Vue d’ensemble du filtrage DNS</p>
      </div>

      <div className="grid grid-cols-2 gap-3 sm:gap-4 xl:grid-cols-4">
        <StatCard
          title="Requêtes (24h)"
          value={overview?.totalQueries24h}
          failed={overviewFailed}
          detail={{ value: overview?.cacheHitRate, prefix: "Taux de cache : ", suffix: " %" }}
          icon={Activity}
        />
        <StatCard
          title="Bloquées (24h)"
          value={overview?.blockedQueries24h}
          failed={overviewFailed}
          detail={{ value: overview?.blockedPercent, suffix: " % du trafic" }}
          icon={Ban}
        />
        <StatCard
          title="Clients actifs (24h)"
          value={overview?.activeClients24h}
          failed={overviewFailed}
          icon={Users}
        />
        <StatCard
          title="Entrées des listes"
          value={overview?.blocklistEntries}
          failed={overviewFailed}
          icon={Shield}
        />
      </div>

      <div className="grid gap-6 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
        <Card>
          <CardHeader>
            <CardTitle>
              <h2>Activité DNS (24h)</h2>
            </CardTitle>
          </CardHeader>
          <CardContent>
            <div className="h-80">
              {!timeline &&
                (timelineFailed ? <LoadError /> : <Skeleton className="h-full w-full" />)}
              {timeline?.length === 0 && (
                <Empty icon={ChartLine} title="Aucune requête en 24 heures" className="h-full">
                  Le graphique se remplit dès qu’un appareil utilise MyDNS comme serveur DNS.
                </Empty>
              )}
              {timeline && timeline.length > 0 && (
                <LoadErrorBoundary>
                  <Suspense fallback={<Skeleton className="h-full w-full" />}>
                    <ActivityChart timeline={timeline} />
                  </Suspense>
                </LoadErrorBoundary>
              )}
            </div>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>
              <h2>Top domaines bloqués</h2>
            </CardTitle>
          </CardHeader>
          <CardContent>
            <div className="min-h-80 divide-y divide-border/60">
              {!topBlocked &&
                (topBlockedFailed ? (
                  <LoadError />
                ) : (
                  <SkeletonRows count={TOP_LIMIT} className="h-8" />
                ))}
              {topBlocked?.length === 0 && (
                <Empty icon={ShieldCheck} title="Aucun domaine bloqué" className="h-80">
                  Les domaines bloqués ces dernières 24 heures s’affichent ici.
                </Empty>
              )}
              {topBlocked?.map((item, i) => (
                <div
                  key={item.domain}
                  className="flex min-h-8 items-center justify-between gap-4 text-sm max-sm:py-1.5"
                >
                  <span
                    className="min-w-0 truncate max-sm:wrap-anywhere max-sm:whitespace-normal"
                    title={item.domain}
                  >
                    {item.domain}
                  </span>
                  <RollingCount value={item.count} index={i} total={topBlocked.length} />
                </div>
              ))}
            </div>
          </CardContent>
        </Card>
      </div>

      <QueryFeed />
    </div>
  );
};

export const Route = createFileRoute("/_app/")({
  codeSplitGroupings: [],
  loader: () => prefetchChart(ActivityChart),
  component: DashboardPage,
});
