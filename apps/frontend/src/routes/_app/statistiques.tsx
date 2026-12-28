import { Suspense, useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { ChartColumn, Globe, MonitorSmartphone } from "lucide-react";
import { LoadError, LoadErrorBoundary } from "@/components/LoadErrorBoundary";
import { PeriodFilter, type Days } from "@/components/stats/PeriodFilter";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Empty } from "@/components/ui/empty";
import { Tabs, TabsContent } from "@/components/ui/tabs";
import { RollingCount } from "@/components/ui/rolling-count";
import { Skeleton, SkeletonRows } from "@/components/ui/skeleton";
import { settingsQuery } from "@/api/settings";
import {
  statsTimelineQuery,
  topClientsQuery,
  topDomainsQuery,
  type StatsPeriod,
  type StatsRange,
} from "@/api/stats";
import { prefetchChart, TrafficChart } from "@/lib/charts";

const TOP_LIMIT = 15;
const TOP_LIST = "min-h-[calc(412px+1.5rem)] space-y-2";
const EMPTY_LIST = "h-[412px]";
const CUSTOM = "custom";
const DAY_MS = 86_400_000;
const PERIOD_DAYS: Record<StatsPeriod, number> = { "24h": 1, "7d": 7, "30d": 30, "90d": 90 };

const isPeriod = (value: string): value is StatsPeriod => value in PERIOD_DAYS;

const toRange = ({ from, to }: Days): StatsRange => ({
  from: new Date(from.getFullYear(), from.getMonth(), from.getDate()).toISOString(),
  to: new Date(to.getFullYear(), to.getMonth(), to.getDate() + 1).toISOString(),
});

const daysBack = (days: Days | null, period: StatsPeriod): number =>
  days ? (Date.now() - days.from.getTime()) / DAY_MS : PERIOD_DAYS[period];

const StatsPage = () => {
  const [period, setPeriod] = useState<StatsPeriod>("24h");
  const [days, setDays] = useState<Days | null>(null);
  const range = days ? toRange(days) : { period };

  const { data: timeline, isError: timelineFailed } = useQuery({
    ...statsTimelineQuery(range),
    placeholderData: keepPreviousData,
  });
  const { data: topDomains, isError: topDomainsFailed } = useQuery({
    ...topDomainsQuery(TOP_LIMIT, range),
    placeholderData: keepPreviousData,
  });
  const { data: topClients, isError: topClientsFailed } = useQuery({
    ...topClientsQuery(TOP_LIMIT, range),
    placeholderData: keepPreviousData,
  });
  const { data: settings } = useQuery(settingsQuery);
  const retention = settings?.logRetentionDays;
  const beyondRetention = retention !== undefined && daysBack(days, period) > retention;

  const handlePeriod = (value: string) => {
    if (!isPeriod(value)) return;
    setPeriod(value);
    setDays(null);
  };

  return (
    <div className="w-full space-y-6">
      <div data-sky-quiet>
        <h1 className="text-3xl font-bold">Statistiques</h1>
        <p className="text-muted-foreground">Analyse du trafic DNS filtré</p>
      </div>

      <Tabs value={days ? CUSTOM : period} onValueChange={handlePeriod}>
        <PeriodFilter days={days} onDaysChange={setDays} />
        <TabsContent value={days ? CUSTOM : period} className="space-y-6">
          <Card>
            <CardHeader className="flex-row flex-wrap items-baseline justify-between gap-x-4">
              <CardTitle>Timeline</CardTitle>
              {beyondRetention && (
                <p className="text-xs text-muted-foreground">
                  Les requêtes sont conservées {retention} jours, réglable dans les paramètres.
                </p>
              )}
            </CardHeader>
            <CardContent>
              <div className="h-80">
                {!timeline &&
                  (timelineFailed ? <LoadError /> : <Skeleton className="h-full w-full" />)}
                {timeline?.length === 0 && (
                  <Empty icon={ChartColumn} title="Aucune requête" className="h-full">
                    Aucun appareil n’a utilisé MyDNS pendant cette période.
                  </Empty>
                )}
                <LoadErrorBoundary>
                  <Suspense fallback={<Skeleton className="h-full w-full" />}>
                    {timeline && timeline.length > 0 && <TrafficChart timeline={timeline} />}
                  </Suspense>
                </LoadErrorBoundary>
              </div>
            </CardContent>
          </Card>

          <div className="grid gap-6 lg:grid-cols-2">
            <Card>
              <CardHeader>
                <CardTitle>Top domaines</CardTitle>
              </CardHeader>
              <CardContent className={TOP_LIST}>
                {!topDomains &&
                  (topDomainsFailed ? (
                    <LoadError />
                  ) : (
                    <SkeletonRows count={TOP_LIMIT} className="h-5" />
                  ))}
                {topDomains?.length === 0 && (
                  <Empty icon={Globe} title="Aucun domaine" className={EMPTY_LIST}>
                    Les domaines les plus demandés de la période s’affichent ici.
                  </Empty>
                )}
                {topDomains?.map((d, i) => (
                  <div key={d.domain} className="flex items-center gap-3 text-sm">
                    <span className="w-6 text-muted-foreground">{i + 1}</span>
                    <span
                      className="min-w-0 flex-1 truncate max-sm:wrap-anywhere max-sm:whitespace-normal"
                      title={d.domain}
                    >
                      {d.domain}
                    </span>
                    <RollingCount value={d.count} index={i} total={topDomains.length} />
                  </div>
                ))}
              </CardContent>
            </Card>
            <Card>
              <CardHeader>
                <CardTitle>Top clients</CardTitle>
              </CardHeader>
              <CardContent className={TOP_LIST}>
                {!topClients &&
                  (topClientsFailed ? (
                    <LoadError />
                  ) : (
                    <SkeletonRows count={TOP_LIMIT} className="h-5" />
                  ))}
                {topClients?.length === 0 && (
                  <Empty icon={MonitorSmartphone} title="Aucun client" className={EMPTY_LIST}>
                    Les appareils les plus actifs de la période s’affichent ici.
                  </Empty>
                )}
                {topClients?.map((c, i) => (
                  <div key={c.ip} className="flex items-center gap-3 text-sm">
                    <span className="w-6 text-muted-foreground">{i + 1}</span>
                    <span
                      className="min-w-0 flex-1 truncate max-sm:wrap-anywhere max-sm:whitespace-normal"
                      title={c.alias ?? c.ip}
                    >
                      {c.alias ?? c.ip}
                    </span>
                    <RollingCount value={c.count} index={i} total={topClients.length} />
                  </div>
                ))}
              </CardContent>
            </Card>
          </div>
        </TabsContent>
      </Tabs>
    </div>
  );
};

export const Route = createFileRoute("/_app/statistiques")({
  loader: () => prefetchChart(TrafficChart),
  component: StatsPage,
});
