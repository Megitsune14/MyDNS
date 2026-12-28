import { useState } from "react";
import { revalidateLogic } from "@tanstack/react-form";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { Clock, ListChecks, Plus, RefreshCw, Shield } from "lucide-react";
import { SourceList } from "@/components/blocklists/SourceList";
import { StatCard } from "@/components/dashboard/StatCard";
import { useAppForm } from "@/components/form/useAppForm";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { SwapText } from "@/components/ui/swap-text";
import { ConfirmLabel } from "@/components/ui/confirm-label";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import {
  blocklistSourcesQuery,
  blocklistStatusQuery,
  createBlocklistSourceMutation,
  syncBlocklistsMutation,
} from "@/api/blocklists";
import { sourceSchema } from "@/lib/schemas";
import { formatDay, formatTime } from "@/lib/utils";

const BlocklistsPage = () => {
  const [showForm, setShowForm] = useState(false);

  const { data: sources, isError: sourcesFailed } = useQuery(blocklistSourcesQuery);
  const { data: status, isError: statusFailed } = useQuery(blocklistStatusQuery);

  const syncAll = useMutation(syncBlocklistsMutation);
  const createSource = useMutation(createBlocklistSourceMutation);

  const syncing = syncAll.isPending || status?.syncing === true;

  const form = useAppForm({
    defaultValues: { name: "", url: "" },
    validationLogic: revalidateLogic(),
    validators: { onDynamic: sourceSchema },
    onSubmit: ({ value, formApi }) =>
      createSource.mutate(
        { ...sourceSchema.parse(value), enabled: true, format: "domains", schedule: "daily" },
        {
          onSuccess: () => {
            setShowForm(false);
            formApi.reset();
          },
        },
      ),
  });

  return (
    <div className="page-fit">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div data-sky-quiet>
          <h1 className="text-3xl font-bold">Listes de blocage</h1>
          <p className="text-muted-foreground">Sources des domaines à bloquer</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Dialog open={showForm} onOpenChange={setShowForm}>
            <DialogTrigger asChild>
              <Button variant="outline">
                <Plus className="size-4" /> Ajouter
              </Button>
            </DialogTrigger>
            <DialogContent aria-describedby={undefined}>
              <DialogTitle>Ajouter une liste</DialogTitle>
              <form.AppForm>
                <form.Form className="mt-6 space-y-4">
                  <form.AppField name="name">
                    {(field) => <field.TextField label="Nom" placeholder="Ma liste" />}
                  </form.AppField>
                  <form.AppField name="url">
                    {(field) => (
                      <field.VerbatimField label="URL" placeholder="https://…" inputMode="url" />
                    )}
                  </form.AppField>
                  <form.SubmitButton className="mt-2" disabled={createSource.isPending}>
                    Créer
                  </form.SubmitButton>
                </form.Form>
              </form.AppForm>
            </DialogContent>
          </Dialog>
          <Button onClick={() => syncAll.mutate()} disabled={syncing}>
            <ConfirmLabel succeededAt={syncAll.isSuccess ? syncAll.submittedAt : 0} done="Terminé">
              <RefreshCw className={`size-4 ${syncing ? "animate-spin" : ""}`} />
              <SwapText
                value={syncing ? "Synchronisation…" : "Synchroniser tout"}
                options={["Synchronisation…", "Synchroniser tout"]}
              />
            </ConfirmLabel>
          </Button>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 sm:gap-4">
        <StatCard
          title="Entrées des listes"
          value={status?.entryCount}
          failed={statusFailed}
          detail="domaines bloqués"
          icon={Shield}
        />
        <StatCard
          title="Listes actives"
          value={sources?.filter(({ enabled }) => enabled).length}
          failed={sourcesFailed}
          detail={{ value: sources?.length, prefix: "sur " }}
          icon={ListChecks}
        />
        <StatCard
          title="Dernière synchronisation"
          value={status && (status.lastSyncAt ? formatTime(status.lastSyncAt) : "Jamais")}
          failed={statusFailed}
          detail={status?.lastSyncAt ? formatDay(status.lastSyncAt) : "aucune pour le moment"}
          icon={Clock}
          className="max-sm:col-span-2"
        />
      </div>

      <Card className="md:min-h-0 md:flex-1">
        <CardHeader>
          <CardTitle>Sources</CardTitle>
        </CardHeader>
        <CardContent className="flex min-h-0 flex-1 flex-col">
          <SourceList sources={sources} failed={sourcesFailed} onAdd={() => setShowForm(true)} />
        </CardContent>
      </Card>
    </div>
  );
};

export const Route = createFileRoute("/_app/listes")({
  component: BlocklistsPage,
});
