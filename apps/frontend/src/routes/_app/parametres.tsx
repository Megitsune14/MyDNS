import type { ReactNode } from "react";
import type { SettingsPatch } from "@mydns/shared";
import { revalidateLogic } from "@tanstack/react-form";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { KeyRound, RefreshCw } from "lucide-react";
import { OptionSelect } from "@/components/OptionSelect";
import { useAppForm } from "@/components/form/useAppForm";
import { Button } from "@/components/ui/button";
import { ConfirmLabel } from "@/components/ui/confirm-label";
import { Label } from "@/components/ui/label";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { changePasswordMutation } from "@/api/auth";
import {
  flushCacheMutation,
  settingsQuery,
  systemInfoQuery,
  updateSettingsMutation,
} from "@/api/settings";
import { passwordSchema, settingsSchema } from "@/lib/schemas";
import { formatBytes, formatNumber, formatUptime } from "@/lib/utils";

const BLOCK_RESPONSES = [
  { value: "null_ip", label: "0.0.0.0 (null IP)" },
  { value: "nxdomain", label: "NXDOMAIN" },
] as const;

const SystemRow = ({ label, children }: { label: string; children: ReactNode }) => {
  return (
    <div className="flex justify-between gap-4">
      <span className="text-muted-foreground">{label}</span>
      <span className="flex-1 text-right">{children}</span>
    </div>
  );
};

const SettingsPage = () => {
  const { data: settings } = useQuery(settingsQuery);
  const { data: system } = useQuery(systemInfoQuery);

  const updateSettings = useMutation(updateSettingsMutation);
  const saveSettings = useMutation(updateSettingsMutation);
  const changePassword = useMutation(changePasswordMutation);
  const flushCache = useMutation(flushCacheMutation);

  const settingsForm = useAppForm({
    defaultValues: {
      upstreams: settings?.upstreams.join(", ") ?? "",
      logRetentionDays: String(settings?.logRetentionDays ?? ""),
      rateLimitPerIp: String(settings?.rateLimitPerIp ?? ""),
    },
    validationLogic: revalidateLogic(),
    validators: { onDynamic: settingsSchema },
    onSubmit: ({ value, formApi }) => {
      const parsed = settingsSchema.parse(value);
      const data: SettingsPatch = {};
      if (formApi.getFieldMeta("upstreams")?.isDirty) {
        data.upstreams = parsed.upstreams;
      }
      if (formApi.getFieldMeta("logRetentionDays")?.isDirty) {
        data.logRetentionDays = parsed.logRetentionDays;
      }
      if (formApi.getFieldMeta("rateLimitPerIp")?.isDirty) {
        data.rateLimitPerIp = parsed.rateLimitPerIp;
      }
      saveSettings.mutate(data, { onSuccess: () => formApi.reset() });
    },
  });

  const passwordForm = useAppForm({
    defaultValues: { currentPassword: "", newPassword: "" },
    validationLogic: revalidateLogic(),
    validators: { onDynamic: passwordSchema },
    onSubmit: ({ value, formApi }) =>
      changePassword.mutate(value, { onSuccess: () => formApi.reset() }),
  });

  return (
    <div className="w-full space-y-6">
      <div data-sky-quiet>
        <h1 className="text-3xl font-bold">Paramètres</h1>
        <p className="text-muted-foreground">Configuration du serveur DNS</p>
      </div>

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle>DNS</CardTitle>
          </CardHeader>
          <CardContent>
            <settingsForm.AppForm>
              <settingsForm.Form className="space-y-4">
                <settingsForm.AppField name="upstreams">
                  {(field) => (
                    <field.VerbatimField
                      label="Serveurs upstream (séparés par virgule)"
                      disabled={!settings}
                    />
                  )}
                </settingsForm.AppField>
                <div className="space-y-2">
                  <Label htmlFor="block-response">Réponse de blocage</Label>
                  <OptionSelect
                    id="block-response"
                    disabled={!settings}
                    value={settings?.blockResponse}
                    options={BLOCK_RESPONSES}
                    onValueChange={(blockResponse) => updateSettings.mutate({ blockResponse })}
                  />
                </div>
                <div className="flex items-center justify-between gap-4">
                  <Label htmlFor="log-blocked-only">Logger uniquement les bloquées</Label>
                  {settings ? (
                    <Switch
                      id="log-blocked-only"
                      checked={settings.logBlockedOnly}
                      onCheckedChange={(v) => updateSettings.mutate({ logBlockedOnly: v })}
                    />
                  ) : (
                    <Skeleton className="h-6 w-11 rounded-full" />
                  )}
                </div>
                <settingsForm.AppField name="logRetentionDays">
                  {(field) => (
                    <field.NumberField
                      label="Rétention des logs (jours)"
                      min={1}
                      max={365}
                      disabled={!settings}
                    />
                  )}
                </settingsForm.AppField>
                <settingsForm.AppField name="rateLimitPerIp">
                  {(field) => (
                    <field.NumberField
                      label="Rate limit (req/s par IP)"
                      min={10}
                      max={1000}
                      disabled={!settings}
                    />
                  )}
                </settingsForm.AppField>
                <settingsForm.SubmitButton
                  className="mt-1"
                  disabled={!settings || saveSettings.isPending}
                >
                  <ConfirmLabel
                    succeededAt={saveSettings.isSuccess ? saveSettings.submittedAt : 0}
                    done="Enregistré"
                  >
                    Sauvegarder
                  </ConfirmLabel>
                </settingsForm.SubmitButton>
              </settingsForm.Form>
            </settingsForm.AppForm>
          </CardContent>
        </Card>

        <div className="flex flex-col gap-6">
          <Card>
            <CardHeader>
              <CardTitle>Sécurité</CardTitle>
            </CardHeader>
            <CardContent>
              <passwordForm.AppForm>
                <passwordForm.Form className="space-y-4">
                  <div className="grid gap-4 xl:grid-cols-2">
                    <passwordForm.AppField name="currentPassword">
                      {(field) => (
                        <field.PasswordField
                          label="Mot de passe actuel"
                          autoComplete="current-password"
                        />
                      )}
                    </passwordForm.AppField>
                    <passwordForm.AppField name="newPassword">
                      {(field) => (
                        <field.PasswordField
                          label="Nouveau mot de passe"
                          autoComplete="new-password"
                        />
                      )}
                    </passwordForm.AppField>
                  </div>
                  <passwordForm.SubmitButton
                    className="mt-2"
                    variant="outline"
                    disabled={changePassword.isPending}
                  >
                    <ConfirmLabel
                      succeededAt={changePassword.isSuccess ? changePassword.submittedAt : 0}
                      done="Mot de passe mis à jour"
                    >
                      <KeyRound className="size-4" /> Changer le mot de passe
                    </ConfirmLabel>
                  </passwordForm.SubmitButton>
                </passwordForm.Form>
              </passwordForm.AppForm>
              <output className="sr-only">
                {changePassword.isSuccess && "Mot de passe mis à jour"}
              </output>
            </CardContent>
          </Card>

          <Card className="flex-1">
            <CardHeader className="flex-row flex-wrap items-center justify-between gap-4">
              <CardTitle>Système</CardTitle>
              <Button
                variant="outline"
                className="-my-1.5"
                onClick={() => flushCache.mutate()}
                disabled={flushCache.isPending}
              >
                <ConfirmLabel
                  succeededAt={flushCache.isSuccess ? flushCache.submittedAt : 0}
                  done="Cache vidé"
                >
                  <RefreshCw className="size-4" /> Vider le cache DNS
                </ConfirmLabel>
              </Button>
            </CardHeader>
            <CardContent className="space-y-3 text-sm">
              <SystemRow label="Version">{system?.version ?? "—"}</SystemRow>
              <SystemRow label="Uptime">{system ? formatUptime(system.uptime) : "—"}</SystemRow>
              <SystemRow label="Mémoire RSS">
                {system ? formatBytes(system.memoryUsage.rss) : "—"}
              </SystemRow>
              <SystemRow label="Cache DNS">
                {system
                  ? `${formatNumber(system.cache.size)} / ${formatNumber(system.cache.maxEntries)}`
                  : "—"}
              </SystemRow>
              <SystemRow label="Requêtes totales">
                {system ? formatNumber(system.dns.queriesTotal) : "—"}
              </SystemRow>
            </CardContent>
          </Card>
        </div>
      </div>
    </div>
  );
};

export const Route = createFileRoute("/_app/parametres")({
  component: SettingsPage,
});
