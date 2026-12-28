import type { Device, QueryAction } from "@mydns/shared";
import { useLayoutEffect, useRef, useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Download, List, Search, SearchX, Trash2 } from "lucide-react";
import { DangerDialog } from "@/components/DangerDialog";
import { OptionSelect } from "@/components/OptionSelect";
import { useAppForm } from "@/components/form/useAppForm";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Combobox } from "@/components/ui/combobox";
import { Empty } from "@/components/ui/empty";
import { InputGroup, INPUT_GROUP_INPUT } from "@/components/ui/input-group";
import { SkeletonRows } from "@/components/ui/skeleton";
import { ActionBadge } from "@/components/queries/ActionBadge";
import { SortButton } from "@/components/queries/SortButton";
import { Pagination } from "@/components/queries/Pagination";
import { devicesQuery } from "@/api/devices";
import {
  exportQueryLogMutation,
  purgeQueryLogMutation,
  queryLogQuery,
  type LogOrder,
} from "@/api/queryLog";
import { cn, formatCount, formatDate } from "@/lib/utils";
import { isTouchFirst } from "@/lib/touch";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { useScrollTop } from "@/lib/useScrollTop";

const COLUMNS =
  "md:grid-cols-[minmax(10rem,1fr)_3fr_minmax(7.25rem,1fr)_minmax(6.5rem,1fr)_4.5rem]";
const ACTIONS = [
  { value: "all", label: "Toutes les actions" },
  { value: "allowed", label: "Autorisées" },
  { value: "blocked", label: "Bloquées" },
  { value: "cached", label: "Cache" },
] as const;
const NEWEST_FIRST: LogOrder = { sort: "timestamp", direction: "desc" };
const ORDERS: readonly { value: string; label: string; order: LogOrder }[] = [
  { label: "Plus récentes", order: NEWEST_FIRST },
  { label: "Plus anciennes", order: { sort: "timestamp", direction: "asc" } as const },
  { label: "Domaine, A à Z", order: { sort: "domain", direction: "asc" } as const },
  { label: "Domaine, Z à A", order: { sort: "domain", direction: "desc" } as const },
  { label: "Plus lentes", order: { sort: "responseTimeMs", direction: "desc" } as const },
  { label: "Plus rapides", order: { sort: "responseTimeMs", direction: "asc" } as const },
].map((option) => ({ ...option, value: `${option.order.sort} ${option.order.direction}` }));
const ROW_HEIGHT = { phone: 64, wide: 40 };
const ROW_CLASS = "min-h-16 border-b border-border/60 max-md:py-2 md:h-10 md:min-h-0";

const QueriesPage = () => {
  "use no memo";

  const [page, setPage] = useState(1);
  const [domain, setDomain] = useState("");
  const [action, setAction] = useState<QueryAction | "">("");
  const [client, setClient] = useState<Device | null>(null);
  const [order, setOrder] = useState<LogOrder>(NEWEST_FIRST);
  const [purgeOpen, setPurgeOpen] = useState(false);
  const parentRef = useRef<HTMLDivElement>(null);

  const filters = { domain, action, clientIp: client?.ip ?? "" };
  const filtered = Object.values(filters).some(Boolean);

  const { data, isPlaceholderData } = useQuery(queryLogQuery({ page, order, ...filters }));
  const { data: devices } = useQuery(devicesQuery);
  useScrollTop(parentRef, JSON.stringify([page, order, filters]), isPlaceholderData);

  const rowHeight = useMediaQuery("(width >= 48rem)") ? ROW_HEIGHT.wide : ROW_HEIGHT.phone;
  const items = data?.items ?? [];
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => parentRef.current,
    getItemKey: (index) => items[index]._id,
    estimateSize: () => rowHeight,
    overscan: 10,
  });
  useLayoutEffect(() => virtualizer.measure(), [virtualizer, rowHeight]);

  const searchForm = useAppForm({
    defaultValues: { domain: "" },
    onSubmit: ({ value }) => {
      setDomain(value.domain);
      if (isTouchFirst() && document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
      setPage(1);
    },
  });

  const purge = useMutation(purgeQueryLogMutation);
  const exportCsv = useMutation(exportQueryLogMutation);

  const handleExport = () => {
    exportCsv.mutate(filters);
  };

  const handleOrder = (next: LogOrder) => {
    setOrder(next);
    setPage(1);
  };

  const clearFilters = () => {
    searchForm.reset();
    setDomain("");
    setAction("");
    setClient(null);
    setPage(1);
  };

  return (
    <div className="page-fit">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div data-sky-quiet>
          <h1 className="text-3xl font-bold">Requêtes DNS</h1>
          {data ? (
            <p className="text-muted-foreground">
              {formatCount(data.total, "requête enregistrée", "requêtes enregistrées")}
            </p>
          ) : (
            <SkeletonRows count={1} className="h-6.5 w-56" />
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" onClick={handleExport}>
            <Download className="size-4" /> Exporter CSV
          </Button>
          <DangerDialog
            open={purgeOpen}
            onOpenChange={setPurgeOpen}
            trigger={
              <Button variant="destructive">
                <Trash2 className="size-4" /> Purger les logs
              </Button>
            }
            title={"Purger les logs\u00a0?"}
            acceptLabel="Supprimer"
            declineLabel="Annuler"
            onAccept={() => purge.mutate(undefined, { onSuccess: () => setPurgeOpen(false) })}
            pending={purge.isPending}
          >
            Toutes les requêtes enregistrées seront supprimées définitivement.
          </DangerDialog>
        </div>
      </div>

      <div className="flex flex-wrap gap-3">
        <searchForm.AppForm>
          <searchForm.Form className="w-full sm:w-72">
            <InputGroup>
              <searchForm.AppField name="domain">
                {(field) => (
                  <field.VerbatimField
                    label="Filtrer par domaine"
                    hideLabel
                    placeholder="Filtrer par domaine…"
                    inputMode="url"
                    enterKeyHint="search"
                    className={INPUT_GROUP_INPUT}
                  />
                )}
              </searchForm.AppField>
              <searchForm.SubmitButton variant="ghost" size="icon" aria-label="Rechercher">
                <Search className="size-4" />
              </searchForm.SubmitButton>
            </InputGroup>
          </searchForm.Form>
        </searchForm.AppForm>
        <OptionSelect
          aria-label="Filtrer par action"
          value={action || "all"}
          options={ACTIONS}
          onValueChange={(value) => {
            setAction(value === "all" ? "" : value);
            setPage(1);
          }}
          className="w-full sm:w-52"
        />
        <Combobox
          items={devices ?? []}
          value={client}
          onValueChange={(next) => {
            setClient(next);
            setPage(1);
          }}
          getKey={(device) => device.ip}
          getLabel={(device) => (device.alias ? `${device.alias} (${device.ip})` : device.ip)}
          label="Filtrer par client"
          placeholder="Tous les clients"
          emptyLabel="Aucun client trouvé"
          clearLabel="Afficher tous les clients"
          className="w-full sm:w-80"
        />
        <OptionSelect
          aria-label="Trier"
          value={`${order.sort} ${order.direction}`}
          options={ORDERS}
          onValueChange={(value) => {
            const next = ORDERS.find((option) => option.value === value);
            if (next) handleOrder(next.order);
          }}
          className="w-full sm:w-52 md:hidden"
        />
      </div>

      <Card className="md:min-h-0 md:flex-1">
        <CardHeader className="px-4 md:px-6">
          <CardTitle>Historique</CardTitle>
        </CardHeader>
        <CardContent className="flex min-h-0 flex-1 flex-col px-4 md:px-6">
          <div
            className={cn(
              "hidden gap-2 border-b border-border pb-2.5 text-xs text-muted-foreground md:grid",
              COLUMNS,
            )}
          >
            <SortButton
              column="timestamp"
              label="Horodatage"
              order={order}
              onChange={handleOrder}
            />
            <SortButton column="domain" label="Domaine" order={order} onChange={handleOrder} />
            <span>Client</span>
            <span>Action</span>
            <SortButton
              column="responseTimeMs"
              label="Temps"
              order={order}
              onChange={handleOrder}
            />
          </div>
          <div
            ref={parentRef}
            className={cn(
              "h-[min(520px,65svh)] overflow-auto md:h-auto md:min-h-0 md:flex-1 transition-opacity duration-150 ease-out",
              isPlaceholderData && "opacity-60 delay-100",
            )}
          >
            {!data && <SkeletonRows count={13} className={ROW_CLASS} />}
            {data?.items.length === 0 &&
              (filtered ? (
                <Empty
                  icon={SearchX}
                  title="Aucun résultat"
                  className="h-full"
                  action={
                    <Button variant="outline" onClick={clearFilters}>
                      Effacer les filtres
                    </Button>
                  }
                >
                  Aucune requête ne correspond à ces filtres.
                </Empty>
              ) : (
                <Empty icon={List} title="Aucune requête enregistrée" className="h-full">
                  L’historique se remplit dès qu’un appareil utilise MyDNS comme serveur DNS.
                </Empty>
              ))}
            <div style={{ height: `${virtualizer.getTotalSize()}px`, position: "relative" }}>
              {virtualizer.getVirtualItems().map((row) => {
                const q = items[row.index];
                return (
                  <div
                    key={q._id}
                    ref={virtualizer.measureElement}
                    data-index={row.index}
                    className={cn(
                      "absolute left-0 flex w-full flex-col justify-center gap-1 text-sm md:grid md:items-center md:gap-2",
                      COLUMNS,
                      ROW_CLASS,
                    )}
                    style={{ transform: `translateY(${row.start}px)` }}
                  >
                    <div className="flex items-center justify-between gap-2 md:contents">
                      <span
                        className="min-w-0 wrap-anywhere md:order-2 md:truncate"
                        title={q.domain}
                      >
                        {q.domain}
                      </span>
                      <span className="shrink-0 md:order-4">
                        <ActionBadge action={q.action} />
                      </span>
                    </div>
                    <div className="flex items-center gap-2 text-xs text-muted-foreground md:contents md:text-sm">
                      <span className="shrink-0 md:order-1 md:truncate">
                        {formatDate(q.timestamp)}
                      </span>
                      <span
                        className="flex-1 truncate md:order-3 md:text-foreground"
                        title={q.clientIp}
                      >
                        {q.clientIp}
                      </span>
                      <span className="shrink-0 md:order-5 md:text-foreground">
                        {q.responseTimeMs} ms
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
          <Pagination page={page} totalPages={data?.totalPages} onChange={setPage} />
        </CardContent>
      </Card>
    </div>
  );
};

export const Route = createFileRoute("/_app/requetes")({
  component: QueriesPage,
});
