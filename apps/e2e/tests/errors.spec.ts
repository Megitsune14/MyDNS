import { expect, test, type Page } from "@playwright/test";
import { login, open, select } from "./navigation";
import { MyDns, PASSWORD } from "./server";

const mydns = new MyDns();
const problems: string[] = [];

test.beforeAll(() => mydns.start());
test.afterAll(() => mydns.stop());

test.beforeEach(({ page }) => {
  problems.length = 0;
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("response", (response) => {
    if (response.status() >= 400) problems.push(`${response.status()} ${response.url()}`);
  });
});

const refuseSettings = async (page: Page) => {
  await page.route(/\/settings$/, (route) =>
    route.request().method() === "PATCH"
      ? route.fulfill({
          status: 400,
          json: { error: { formErrors: [], fieldErrors: { rateLimitPerIp: ["Non"] } } },
        })
      : route.fallback(),
  );
  await page.getByLabel("Rate limit (req/s par IP)").fill("50");
  await page.getByRole("button", { name: "Sauvegarder" }).click();
};

test("the log retention is only saved with the button", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Paramètres");
  const patches: unknown[] = [];
  page.on("request", (request) => {
    if (request.method() === "PATCH") patches.push(request.postDataJSON());
  });
  const retention = page.getByLabel("Rétention des logs (jours)");
  await retention.fill("");
  await retention.pressSequentially("30");
  await expect(retention).toHaveValue("30");
  expect(patches).toEqual([]);
  await page.getByRole("button", { name: "Sauvegarder" }).click();
  await expect.poll(() => patches).toEqual([{ logRetentionDays: 30 }]);
  await page.reload();
  await expect(retention).toHaveValue("30");
  expect(problems).toEqual([]);
});

test("a failed action shows its error until it is dismissed", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Paramètres");
  await refuseSettings(page);
  await expect(page.getByRole("alert")).toContainText("rateLimitPerIp");
  await page.getByRole("button", { name: "Fermer le message" }).click();
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(problems).toEqual([`400 ${mydns.url}/api/v1/settings`]);
});

test("a refused blocklist shows its error in the form", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Listes de blocage");
  await page.getByRole("button", { name: "Ajouter" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Nom").fill("Invalide");
  await dialog.getByLabel("URL").fill("https://lists.example");
  await page.route(/blocklists\/sources$/, (route) =>
    route.fulfill({
      status: 400,
      json: { error: { formErrors: [], fieldErrors: { url: ["Invalid url"] } } },
    }),
  );
  await dialog.getByRole("button", { name: "Créer" }).click();
  await expect(dialog.getByRole("alert")).toContainText("url");
  expect(problems).toEqual([`400 ${mydns.url}/api/v1/blocklists/sources`]);
});

test("changing the password confirms it on the page", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Paramètres");
  await page.getByLabel("Mot de passe actuel").fill(PASSWORD);
  await page.getByLabel("Nouveau mot de passe").fill(PASSWORD);
  await page.getByRole("button", { name: "Changer le mot de passe" }).click();
  await expect(page.getByRole("status")).toHaveText("Mot de passe mis à jour");
  await expect(page.getByLabel("Mot de passe actuel")).toHaveValue("");
  expect(problems).toEqual([]);
});

test("a failed login can be sent again without changing the form", async ({ page }) => {
  await page.route(/auth\/login/, (route) => route.abort(), { times: 1 });
  await page.goto(mydns.url);
  await page.getByLabel("Identifiant").fill("admin");
  await page.getByLabel("Mot de passe").fill(PASSWORD);
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(page.getByRole("alert")).not.toBeEmpty();
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(page.getByRole("heading", { name: "Tableau de bord" })).toBeVisible();
  expect(problems).toEqual([]);
});

test("saving one setting keeps the others and shows the saved value", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Paramètres");
  const upstreams = page.getByLabel(/Serveurs upstream/);
  const rateLimit = page.getByLabel("Rate limit (req/s par IP)");
  await expect(upstreams).not.toHaveValue("");
  const before = await upstreams.inputValue();
  await rateLimit.fill("123");
  await select(page, "Réponse de blocage", "NXDOMAIN");
  await expect(page.getByLabel("Réponse de blocage")).toHaveText("NXDOMAIN");
  await expect(rateLimit).toHaveValue("123");
  const saved = page.waitForRequest((request) => request.method() === "PATCH");
  await rateLimit.press("Enter");
  expect((await saved).postDataJSON()).toEqual({ rateLimitPerIp: 123 });
  await expect(rateLimit).toHaveValue("123");
  await expect(upstreams).toHaveValue(before);
  const restored = page.waitForResponse((response) => response.request().method() === "PATCH");
  await select(page, "Réponse de blocage", "0.0.0.0");
  await restored;
  expect(problems).toEqual([]);
});

test("a refused password change keeps what was typed, an accepted one clears it", async ({
  page,
}) => {
  await login(page, mydns.url);
  await open(page, "Paramètres");
  const current = page.getByLabel("Mot de passe actuel");
  const next = page.getByLabel("Nouveau mot de passe");
  const submit = page.getByRole("button", { name: "Changer le mot de passe" });
  await current.fill("wrong-password");
  await next.fill("short");
  await submit.click();
  await expect(next).toHaveAccessibleDescription("8 caractères minimum");
  expect(problems).toEqual([]);
  await next.fill(PASSWORD);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await submit.click();
  await expect(page.getByRole("alert")).not.toBeEmpty();
  await expect(current).toHaveValue("wrong-password");
  await expect(next).toHaveValue(PASSWORD);
  expect(problems).toEqual([`400 ${mydns.url}/api/v1/settings/password`]);

  await current.fill(PASSWORD);
  await submit.click();
  await expect(current).toHaveValue("");
  await expect(next).toHaveValue("");
});

test("adding a rule clears its domain and comment but keeps its type", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Règles");
  await select(page, "Type", "Autoriser");
  await page.getByLabel("Domaine / motif").fill("*.allowed.example");
  await page.getByLabel("Commentaire").fill("Test");
  const created = page.waitForRequest((request) => request.method() === "POST");
  await page.getByRole("button", { name: "Ajouter" }).click();
  expect((await created).postDataJSON()).toMatchObject({
    type: "allow",
    pattern: "*.allowed.example",
    patternType: "wildcard",
    comment: "Test",
  });
  await expect(page.getByLabel("Domaine / motif")).toHaveValue("");
  await expect(page.getByLabel("Commentaire")).toHaveValue("");
  await expect(page.getByLabel("Type")).toHaveText("Autoriser");
  await page.getByLabel("Commentaire").fill("Suivante");
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(problems).toEqual([]);
});

test("a regex rule between slashes blocks, and an invalid one is refused", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Règles");
  const pattern = page.getByLabel("Domaine / motif");
  await pattern.fill("/(unclosed/");
  await page.getByRole("button", { name: "Ajouter" }).click();
  await expect(page.getByRole("alert")).toContainText("Invalid regex");
  await expect(pattern).toHaveValue("/(unclosed/");
  expect(problems).toEqual([`400 ${mydns.url}/api/v1/rules`]);

  await pattern.fill("/^regex\\d+\\./");
  await page.getByRole("button", { name: "Ajouter" }).click();
  await expect(page.getByText("/^regex\\d+\\./")).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(await mydns.resolve("regex42.example")).toBe("0.0.0.0");
  expect(await mydns.resolve("regex.example")).toBe("192.0.2.1");
  await page.getByRole("button", { name: /Supprimer la règle .*regex/ }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Supprimer" }).click();
  await expect(page.getByText("/^regex\\d+\\./")).toHaveCount(0);
});

test("invalid fields show their error, are not sent, and recover once corrected", async ({
  page,
}) => {
  await page.addInitScript(() =>
    document.addEventListener("securitypolicyviolation", (event) => {
      if (event.blockedURI === "eval") throw new Error("eval is blocked by the security policy");
    }),
  );
  const sent: string[] = [];
  page.on("request", (request) => {
    if (request.method() !== "GET") sent.push(request.url());
  });

  await page.goto(mydns.url);
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(page.getByLabel("Identifiant")).toHaveAccessibleDescription("Champ obligatoire");
  await expect(page.getByLabel("Mot de passe")).toHaveAccessibleDescription("Champ obligatoire");
  expect(sent).toEqual([]);
  await login(page, mydns.url);
  sent.length = 0;

  await open(page, "Paramètres");
  const upstreams = page.getByLabel(/Serveurs upstream/);
  const retention = page.getByLabel("Rétention des logs (jours)");
  const rateLimit = page.getByLabel("Rate limit (req/s par IP)");
  await expect(upstreams).not.toHaveValue("");
  await upstreams.fill("dns.example");
  await retention.fill("400");
  await rateLimit.fill("1");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await page.getByRole("button", { name: "Sauvegarder" }).click();
  await expect(upstreams).toHaveAccessibleDescription("Adresse IP invalide : dns.example");
  await expect(retention).toHaveAccessibleDescription("Nombre entier entre 1 et 365");
  await expect(rateLimit).toHaveAccessibleDescription("Nombre entier entre 10 et 1000");

  await open(page, "Appareils");
  await open(page, "Listes de blocage");
  await page.getByRole("button", { name: "Ajouter" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("URL").fill("invalide");
  await dialog.getByRole("button", { name: "Créer" }).click();
  await expect(dialog.getByLabel("Nom")).toHaveAccessibleDescription("Champ obligatoire");
  await expect(dialog.getByLabel("URL")).toHaveAccessibleDescription(/http/);
  await page.keyboard.press("Escape");

  await open(page, "Règles");
  const pattern = page.getByLabel("Domaine / motif");
  await pattern.fill("pub example");
  await page.getByRole("button", { name: "Ajouter" }).click();
  await expect(pattern).toHaveAccessibleDescription("Domaine invalide");
  expect(sent).toEqual([]);
  await select(page, "Format", "Regex");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await page.getByRole("button", { name: "Ajouter" }).click();
  await expect(page.getByText("pub example")).toBeVisible();
  expect(problems).toEqual([]);
});

test("the security policy lets every font load", async ({ page }) => {
  await page.goto(mydns.url);
  await expect.poll(() => page.evaluate(() => document.fonts.size)).toBe(9);
  const blocked = await page.evaluate(async () => {
    const fonts = [...document.fonts].filter(({ family }) => !family.includes("Fallback"));
    const loads = await Promise.allSettled(fonts.map((font) => font.load()));
    return loads.filter(({ status }) => status === "rejected").length;
  });
  expect(blocked).toBe(0);
});

for (const delay of [0, 100]) {
  test(`an error dismissed ${delay} ms after it appears goes away`, async ({ page }) => {
    await login(page, mydns.url);
    await open(page, "Paramètres");
    await page.evaluate((wait) => {
      const observer = new MutationObserver(() => {
        const close = document.querySelector<HTMLElement>('[aria-label="Fermer le message"]');
        if (!close) return;
        observer.disconnect();
        document.body.dataset.dismissed = "";
        if (wait) setTimeout(() => close.click(), wait);
        else close.click();
      });
      observer.observe(document.body, { childList: true, subtree: true });
    }, delay);
    await refuseSettings(page);
    await expect(page.locator("body[data-dismissed]")).toBeAttached();
    await expect(page.getByRole("alert")).toHaveCount(0);
  });
}
