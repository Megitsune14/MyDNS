import { useState } from "react";
import type { Rule } from "@mydns/shared";
import { revalidateLogic } from "@tanstack/react-form";
import { useMutation, useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { Plus, Scale, Trash2 } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import type * as z from "zod/mini";
import { DangerDialog } from "@/components/DangerDialog";
import { useAppForm } from "@/components/form/useAppForm";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { ConfirmLabel } from "@/components/ui/confirm-label";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Empty } from "@/components/ui/empty";
import { Row, Rows } from "@/components/ui/row-presence";
import { SkeletonRows } from "@/components/ui/skeleton";
import { createRuleMutation, deleteRuleMutation, rulesQuery } from "@/api/rules";
import { ruleSchema } from "@/lib/schemas";

const EMPTY_RULE: z.input<typeof ruleSchema> = {
  type: "deny",
  pattern: "",
  patternType: "exact",
  comment: "",
};

const RULE_TYPES = [
  { value: "deny", label: "Bloquer" },
  { value: "allow", label: "Autoriser" },
] as const;

const PATTERN_TYPES = [
  { value: "exact", label: "Exact" },
  { value: "wildcard", label: "Wildcard (*.example.com)" },
  { value: "regex", label: "Regex" },
] as const;

const DeleteRuleButton = ({ rule }: { rule: Rule }) => {
  const [open, setOpen] = useState(false);
  const deleteRule = useMutation(deleteRuleMutation);

  return (
    <DangerDialog
      open={open}
      onOpenChange={setOpen}
      trigger={
        <Button variant="ghost" size="icon" aria-label={`Supprimer la règle ${rule.pattern}`}>
          <Trash2 className="size-4 text-destructive" />
        </Button>
      }
      title={"Supprimer la règle\u00a0?"}
      acceptLabel="Supprimer"
      declineLabel="Annuler"
      onAccept={() => deleteRule.mutate(rule._id, { onSuccess: () => setOpen(false) })}
      pending={deleteRule.isPending}
    >
      <span className="break-all text-bright">{rule.pattern}</span> sera retiré de la{" "}
      {rule.type === "deny" ? "blacklist" : "whitelist"}.
    </DangerDialog>
  );
};

interface RuleListProps {
  rules: Rule[] | undefined;
  emptyTitle: string;
  emptyText: string;
}

const RuleList = ({ rules, emptyTitle, emptyText }: RuleListProps) => (
  <div className="relative flow-root min-h-46">
    {!rules && (
      <SkeletonRows
        count={3}
        className="h-[49px] border-b border-border/60 not-last:mb-2 pointer-coarse:h-[61px]"
      />
    )}
    {rules && (
      <div>
        <AnimatePresence initial={false}>
          {rules.length === 0 && (
            <motion.div
              className="pointer-events-none absolute inset-0"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.15 }}
            >
              <Empty icon={Scale} title={emptyTitle} className="h-full">
                {emptyText}
              </Empty>
            </motion.div>
          )}
        </AnimatePresence>
        <Rows className="-mb-2">
          {rules.map((r) => (
            <Row key={r._id} className="pb-2">
              <div className="flex items-center justify-between gap-4 border-b border-border/60 py-2">
                <div className="min-w-0 wrap-anywhere">
                  <span className="text-sm">{r.pattern}</span>
                  {r.comment && <p className="text-xs text-muted-foreground">{r.comment}</p>}
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <Badge variant="outline">{r.patternType}</Badge>
                  <DeleteRuleButton rule={r} />
                </div>
              </div>
            </Row>
          ))}
        </Rows>
      </div>
    )}
  </div>
);
const Count = ({ rules }: { rules: unknown[] | undefined }) => {
  return <span className="ml-1 inline-block min-w-9 text-left">({rules?.length ?? "–"})</span>;
};

const RulesPage = () => {
  const { data: allowRules } = useQuery(rulesQuery("allow"));
  const { data: denyRules } = useQuery(rulesQuery("deny"));

  const createRule = useMutation(createRuleMutation);

  const form = useAppForm({
    defaultValues: EMPTY_RULE,
    validationLogic: revalidateLogic(),
    validators: { onDynamic: ruleSchema },
    onSubmit: ({ value, formApi }) =>
      createRule.mutate(
        { ...ruleSchema.parse(value), enabled: true, priority: 0 },
        {
          onSuccess: () =>
            formApi.reset(
              { ...EMPTY_RULE, type: value.type, patternType: value.patternType },
              { keepDefaultValues: true },
            ),
        },
      ),
  });

  return (
    <div className="w-full space-y-6">
      <div data-sky-quiet>
        <h1 className="text-3xl font-bold">Règles</h1>
        <p className="text-muted-foreground">Whitelist et blacklist manuelles</p>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Ajouter une règle</CardTitle>
        </CardHeader>
        <CardContent>
          <form.AppForm>
            <form.Form>
              <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <form.AppField name="type">
                  {(field) => <field.SelectField label="Type" options={RULE_TYPES} />}
                </form.AppField>
                <form.AppField name="patternType">
                  {(field) => <field.SelectField label="Format" options={PATTERN_TYPES} />}
                </form.AppField>
                <form.AppField name="pattern">
                  {(field) => (
                    <field.VerbatimField
                      label="Domaine / motif"
                      placeholder="ads.example.com ou /^ads\./"
                    />
                  )}
                </form.AppField>
                <form.AppField name="comment">
                  {(field) => <field.TextField label="Commentaire" placeholder="Optionnel" />}
                </form.AppField>
              </div>
              <form.SubmitButton className="mt-4" disabled={createRule.isPending}>
                <ConfirmLabel
                  succeededAt={createRule.isSuccess ? createRule.submittedAt : 0}
                  done="Ajoutée"
                >
                  <Plus className="size-4" /> Ajouter
                </ConfirmLabel>
              </form.SubmitButton>
            </form.Form>
          </form.AppForm>
        </CardContent>
      </Card>

      <Tabs defaultValue="deny">
        <TabsList>
          <TabsTrigger value="deny">
            Blacklist <Count rules={denyRules} />
          </TabsTrigger>
          <TabsTrigger value="allow">
            Whitelist <Count rules={allowRules} />
          </TabsTrigger>
        </TabsList>
        <TabsContent value="deny">
          <Card>
            <CardContent className="pt-6">
              <RuleList
                rules={denyRules}
                emptyTitle="Aucune règle de blocage"
                emptyText="Ajoutez un domaine ci-dessus pour le bloquer, même s’il n’est dans aucune liste."
              />
            </CardContent>
          </Card>
        </TabsContent>
        <TabsContent value="allow">
          <Card>
            <CardContent className="pt-6">
              <RuleList
                rules={allowRules}
                emptyTitle="Aucune règle d’autorisation"
                emptyText="Ajoutez un domaine ci-dessus pour l’autoriser, même s’il est dans une liste."
              />
            </CardContent>
          </Card>
        </TabsContent>
      </Tabs>
    </div>
  );
};

export const Route = createFileRoute("/_app/regles")({
  component: RulesPage,
});
