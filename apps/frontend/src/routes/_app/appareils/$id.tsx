import { useRef, useState } from "react";
import { createFileRoute, Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, List } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Empty } from "@/components/ui/empty";
import { Skeleton, SkeletonRows } from "@/components/ui/skeleton";
import { ActionBadge } from "@/components/queries/ActionBadge";
import { Pagination } from "@/components/queries/Pagination";
import { deviceQuery, deviceQueryLogQuery } from "@/api/devices";
import { cn, formatDate, formatNumber } from "@/lib/utils";
import { useScrollTop } from "@/lib/useScrollTop";

const DeviceDetailPage = () => {
  const { id } = Route.useParams();
  const [page, setPage] = useState(1);
  const listRef = useRef<HTMLDivElement>(null);

  const { data: device } = useQuery(deviceQuery(id));
  const { data: queries, isPlaceholderData } = useQuery(deviceQueryLogQuery(id, page));
  useScrollTop(listRef, String(page), isPlaceholderData);

  const blockedPercent = device?.queryCount
    ? Math.round((device.blockedCount / device.queryCount) * 100)
    : 0;

  return (
    <div className="w-full space-y-6">
      <div className="flex items-center gap-4 max-sm:-ml-2 max-sm:gap-1">
        <Button variant="ghost" size="icon" asChild aria-label="Retour aux appareils">
          <Link to="/appareils">
            <ArrowLeft className="size-4" />
          </Link>
        </Button>
        <div className="min-w-0" data-sky-quiet>
          <h1 className="flex min-h-10 items-center text-3xl font-bold wrap-anywhere">
            {device ? (device.alias ?? device.ip) : <Skeleton className="h-6 w-48" />}
          </h1>
          <p className="text-sm text-muted-foreground">{device?.ip ?? "—"}</p>
        </div>
      </div>

      <div className="grid gap-2 sm:grid-cols-3 sm:gap-4">
        <Card>
          <CardContent className="flex items-baseline justify-between gap-4 pt-6 max-sm:px-4 max-sm:py-3 sm:block">
            <p className="text-sm text-muted-foreground">Requêtes</p>
            <p className="text-2xl font-bold">{device ? formatNumber(device.queryCount) : "—"}</p>
          </CardContent>
        </Card>
        <Card>
          <CardContent className="flex items-baseline justify-between gap-4 pt-6 max-sm:px-4 max-sm:py-3 sm:block">
            <p className="text-sm text-muted-foreground">Bloquées</p>
            <p className="text-2xl font-bold">{device ? formatNumber(device.blockedCount) : "—"}</p>
          </CardContent>
        </Card>
        <Card>
          <CardContent className="flex items-baseline justify-between gap-4 pt-6 max-sm:px-4 max-sm:py-3 sm:block">
            <p className="text-sm text-muted-foreground">Taux blocage</p>
            <p className="text-2xl font-bold">{device ? `${blockedPercent} %` : "—"}</p>
          </CardContent>
        </Card>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Requêtes récentes</CardTitle>
        </CardHeader>
        <CardContent>
          <div
            ref={listRef}
            className={cn(
              "h-[min(520px,65svh)] overflow-auto md:h-[520px] transition-opacity duration-150 ease-out",
              isPlaceholderData && "opacity-60 delay-100",
            )}
          >
            <table className="w-full table-fixed text-sm max-md:block">
              <thead className="max-md:hidden">
                <tr className="border-b border-border text-left text-muted-foreground">
                  <th className="pb-2 w-44 pr-4">Horodatage</th>
                  <th className="pb-2 pr-4">Domaine</th>
                  <th className="pb-2 w-28 pr-4">Action</th>
                  <th className="w-20 pb-2">Temps</th>
                </tr>
              </thead>
              <tbody className="max-md:block">
                {queries?.items.map((q) => (
                  <tr
                    key={q._id}
                    className="border-b border-border/60 max-md:grid max-md:grid-cols-[minmax(0,1fr)_auto] max-md:items-center max-md:gap-x-3 max-md:gap-y-1 max-md:py-2"
                  >
                    <td className="whitespace-nowrap text-muted-foreground max-md:row-start-2 max-md:text-xs md:py-2 md:pr-4">
                      {formatDate(q.timestamp)}
                    </td>
                    <td className="max-md:wrap-anywhere md:break-all md:py-2 md:pr-4">
                      {q.domain}
                    </td>
                    <td className="max-md:justify-self-end md:py-2 md:pr-4">
                      <ActionBadge action={q.action} />
                    </td>
                    <td className="max-md:row-start-2 max-md:text-right max-md:text-xs max-md:text-muted-foreground md:py-2">
                      {q.responseTimeMs} ms
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            {queries?.items.length === 0 && (
              <Empty icon={List} title="Aucune requête" className="h-100">
                Les requêtes de cet appareil ont été purgées ou ne sont plus conservées.
              </Empty>
            )}
            {!queries && (
              <SkeletonRows count={12} className="h-16 border-b md:h-[43px] border-border/60" />
            )}
          </div>
          <Pagination page={page} totalPages={queries?.totalPages} onChange={setPage} />
        </CardContent>
      </Card>

      {device && device.tags.length > 0 && (
        <div className="flex flex-wrap gap-2" data-sky-quiet>
          {device.tags.map((tag) => (
            <Badge key={tag} variant="outline">
              {tag}
            </Badge>
          ))}
        </div>
      )}
    </div>
  );
};

export const Route = createFileRoute("/_app/appareils/$id")({
  remountDeps: ({ params }) => params,
  component: DeviceDetailPage,
});
