import { revalidateLogic } from "@tanstack/react-form";
import { useMutation } from "@tanstack/react-query";
import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useAppForm } from "@/components/form/useAppForm";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { ErrorText } from "@/components/ui/error-text";
import { loginMutation } from "@/api/auth";
import { ActivityChart, prefetchChart } from "@/lib/charts";
import { loginSchema } from "@/lib/schemas";

const prefetchDashboard = () => prefetchChart(ActivityChart);

const LoginPage = () => {
  const navigate = useNavigate();
  const login = useMutation(loginMutation);
  const form = useAppForm({
    defaultValues: { username: "", password: "" },
    validationLogic: revalidateLogic(),
    validators: { onDynamic: loginSchema },
    onSubmit: ({ value }) => login.mutate(value, { onSuccess: () => void navigate({ to: "/" }) }),
  });

  return (
    <div className="flex min-h-svh w-full items-center justify-center px-4 py-[calc(1rem+var(--safe-top))]">
      <Card className="w-full max-w-md">
        <CardHeader className="text-center">
          <CardTitle className="text-3xl text-bright">MyDNS</CardTitle>
          <p className="text-sm text-muted-foreground">Filtrage DNS pour homelab</p>
        </CardHeader>
        <CardContent>
          <form.AppForm>
            <form.Form className="space-y-4">
              <form.AppField name="username">
                {(field) => <field.VerbatimField label="Identifiant" autoComplete="username" />}
              </form.AppField>
              <form.AppField name="password">
                {(field) => (
                  <field.PasswordField
                    label="Mot de passe"
                    autoComplete="current-password"
                    enterKeyHint="go"
                  />
                )}
              </form.AppField>
              <p role="alert" className="min-h-5">
                {login.error && <ErrorText>{login.error.message}</ErrorText>}
              </p>
              <form.SubmitButton
                className="w-full motion-safe:enabled:hover:scale-[1.01]"
                disabled={login.isPending}
                onMouseEnter={prefetchDashboard}
                onFocus={prefetchDashboard}
                onTouchStart={prefetchDashboard}
              >
                {login.isPending ? "Connexion…" : "Se connecter"}
              </form.SubmitButton>
            </form.Form>
          </form.AppForm>
        </CardContent>
      </Card>
    </div>
  );
};

export const Route = createFileRoute("/login")({
  codeSplitGroupings: [],
  component: LoginPage,
});
