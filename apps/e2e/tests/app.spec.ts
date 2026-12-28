import { expect, test } from "@playwright/test";
import { login, open } from "./navigation";
import { MyDns } from "./server";

const mydns = new MyDns();
const problems: string[] = [];

const LOG_FLUSH_MS = 2500;

test.beforeAll(async () => {
  await mydns.start();
  await mydns.resolve("ads.example");
  await mydns.resolve("www.example");
  await new Promise((resolve) => setTimeout(resolve, LOG_FLUSH_MS));
});
test.afterAll(() => mydns.stop());

test.beforeEach(({ page }) => {
  problems.length = 0;
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("response", (response) => {
    if (response.status() >= 400) problems.push(`${response.status()} ${response.url()}`);
  });
});

test("login refuses a wrong password, then opens the dashboard", async ({ page }) => {
  await page.goto(mydns.url);
  await expect(page).toHaveURL(/\/login$/);
  await page.getByLabel("Identifiant").fill("admin");
  await page.getByLabel("Mot de passe").fill("wrong");
  const refused = page.waitForResponse(/auth\/login/);
  await page.locator("button[type=submit]").click();
  expect((await refused).status()).toBe(401);
  await expect(page.getByRole("alert")).toHaveText("Identifiants incorrects");
  await expect(page.getByLabel("Identifiant")).toHaveValue("admin");
  await expect(page).toHaveURL(/\/login$/);
  expect(problems).toEqual([`401 ${mydns.url}/api/v1/auth/login`]);
  problems.length = 0;
  await login(page, mydns.url);
  expect(problems).toEqual([]);
});

test("the dashboard shows queries live", async ({ page }) => {
  await login(page, mydns.url);
  const connected = page.waitForEvent("websocket", (socket) => socket.url().includes("/ws/live"));
  await page.reload();
  const socket = await connected;
  await expect(page.getByRole("heading", { name: "Tableau de bord" })).toBeVisible();
  const [frame] = await Promise.all([
    socket.waitForEvent("framereceived"),
    mydns.resolve("tracker.example"),
  ]);
  const event: unknown = JSON.parse(String(frame.payload));
  expect(event).toMatchObject({ data: { domain: "tracker.example" } });
  await expect(page.getByText("tracker.example").first()).toBeVisible();
  expect(problems).toEqual([]);
});

test("the query log can be filtered and exported", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Requêtes DNS");
  await expect(page.getByText("www.example").first()).toBeVisible();
  await page.getByPlaceholder("Filtrer par domaine…").fill("ads.");
  await page.getByPlaceholder("Filtrer par domaine…").press("Enter");
  await expect(page.getByText("www.example")).toHaveCount(0);
  await expect(page.getByText("ads.example").first()).toBeVisible();

  const action = page.getByLabel("Filtrer par action");
  await action.click();
  await page.getByRole("option", { name: "Cache" }).click();
  await expect(page.getByText("ads.example")).toHaveCount(0);
  await action.click();
  await page.getByRole("option", { name: "Toutes les actions" }).click();
  await expect(page.getByText("ads.example").first()).toBeVisible();

  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: /export/i }).click();
  expect((await download).suggestedFilename()).toBe("mydns-queries.csv");

  expect(problems).toEqual([]);
});

test("statistics show the top domains and clients", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Statistiques");
  await expect(page.getByText("ads.example").first()).toBeVisible();
  await expect(page.getByText("127.0.0.1").first()).toBeVisible();
  expect(problems).toEqual([]);
});

test("a blocklist can be added, synced, disabled and deleted", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Listes de blocage");
  await expect(page.getByText("Locale")).toBeVisible();
  await page.getByRole("button", { name: "Ajouter" }).click();
  await page.getByPlaceholder("Ma liste").fill("Casinos");
  await page.getByPlaceholder("https://…").fill(`${mydns.listsUrl}/casinos`);
  await page.getByRole("button", { name: "Créer" }).click();
  await expect(page.getByText("Casinos", { exact: true })).toBeVisible();
  expect(await mydns.resolve("www.casino.example")).toBe("192.0.2.1");

  await page.getByRole("button", { name: "Synchroniser tout" }).click();
  await expect(page.getByText(/^domains · 1 entrée/)).toBeVisible();
  expect(await mydns.resolve("www.casino.example")).toBe("0.0.0.0");

  await expect(page.getByRole("switch")).toHaveCount(2);
  await page.getByRole("switch").first().click();
  await expect.poll(() => mydns.resolve("other.casino.example")).toBe("192.0.2.1");
  const remove = page.getByRole("button", { name: "Supprimer la liste Casinos" });
  const dialog = page.getByRole("alertdialog");
  await remove.click();
  await expect(dialog).toContainText("La liste Casinos ne bloquera plus aucun domaine.");
  await dialog.getByRole("button", { name: "Annuler" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(remove).toBeFocused();
  await remove.click();
  await dialog.getByRole("button", { name: "Supprimer" }).click();
  await expect(page.getByText("Casinos", { exact: true })).toHaveCount(0);
  expect(problems).toEqual([]);
});

test("a rule blocks a domain until it is deleted", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Règles");
  await page.getByPlaceholder(/ads\.example\.com/).fill("blocked-by-me.example");
  await page.getByRole("button", { name: /ajouter/i }).click();
  await expect(page.getByText("blocked-by-me.example")).toBeVisible();
  const remove = page.getByRole("button", { name: "Supprimer la règle blocked-by-me.example" });
  const dialog = page.getByRole("alertdialog");
  await remove.click();
  await expect(dialog).toContainText("blocked-by-me.example sera retiré de la blacklist.");
  await dialog.getByRole("button", { name: "Annuler" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(remove).toBeFocused();
  const before = await mydns.resolve("blocked-by-me.example");
  await remove.click();
  await dialog.getByRole("button", { name: "Supprimer" }).click();
  await expect(page.getByText("blocked-by-me.example")).toHaveCount(0);
  const after = await mydns.resolve("blocked-by-me.example");
  expect([before, after]).toEqual(["0.0.0.0", "192.0.2.1"]);
  expect(problems).toEqual([]);
});

test("a device can be renamed and shows its queries", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Appareils");
  await page
    .getByRole("row", { name: /127\.0\.0\.1/ })
    .getByRole("button")
    .last()
    .click();
  await page
    .getByRole("row", { name: /127\.0\.0\.1/ })
    .getByRole("textbox")
    .fill("Portable");
  await page.getByRole("button", { name: "Sauver" }).click();
  await expect(page.getByText("Portable")).toBeVisible();
  await page
    .getByRole("row", { name: /Portable/ })
    .getByRole("link")
    .first()
    .click();
  await expect(page.getByRole("heading", { level: 1, name: "Portable" })).toBeVisible();
  await expect(page.getByText("ads.example").first()).toBeVisible();
  expect(problems).toEqual([]);
});

test("settings are saved and applied, and the cache can be flushed", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Paramètres");
  const upstreams = page.locator("input").first();
  await expect(upstreams).toHaveValue(/127\.0\.0\.1:\d+/);
  const blockResponse = page.getByLabel("Réponse de blocage");
  await blockResponse.click();
  await page.getByRole("option", { name: "NXDOMAIN" }).click();
  await expect.poll(() => mydns.resolve("ads.example")).toBeUndefined();
  await page.reload();
  await expect(blockResponse).toHaveText("NXDOMAIN");
  await blockResponse.click();
  await page.getByRole("option", { name: "0.0.0.0" }).click();
  await expect.poll(() => mydns.resolve("ads.example")).toBe("0.0.0.0");
  await page.getByRole("button", { name: "Sauvegarder" }).click();

  const cache = page.getByText(/^\d+ \/ 10\s000$/);
  await expect(cache).toBeVisible();
  const flushed = page.waitForResponse(/cache\/flush/);
  await page.getByRole("button", { name: "Vider le cache DNS" }).click();
  await flushed;
  await page.reload();
  await expect(cache).toHaveText(/^0 \/ 10\s000$/);
  expect(problems).toEqual([]);
});

test("every page opens directly from its address", async ({ page }) => {
  await login(page, mydns.url);
  for (const [path, heading] of [
    ["/", "Tableau de bord"],
    ["/requetes", "Requêtes DNS"],
    ["/statistiques", "Statistiques"],
    ["/listes", "Listes de blocage"],
    ["/regles", "Règles"],
    ["/appareils", "Appareils"],
    ["/parametres", "Paramètres"],
  ] as const) {
    await page.goto(mydns.url + path);
    await expect(page.getByRole("heading", { level: 1, name: heading })).toBeVisible();
  }
  expect(problems).toEqual([]);
});

test("a page's code is fetched when its link is hovered, not before", async ({ page }) => {
  await login(page, mydns.url);
  await expect(page.locator(".ts-chart").first()).toBeVisible();
  await page.waitForLoadState("networkidle");
  const scripts: string[] = [];
  page.on("request", (request) => {
    if (request.resourceType() === "script") scripts.push(request.url());
  });
  const link = page.getByRole("link", { name: "Requêtes DNS" });
  const prefetched = page.waitForResponse(/requetes-.*\.js$/);
  await link.hover();
  await (await prefetched).finished();
  await expect(page.getByRole("heading", { level: 1, name: "Tableau de bord" })).toBeVisible();

  scripts.length = 0;
  await link.click();
  await expect(page.getByRole("heading", { level: 1, name: "Requêtes DNS" })).toBeVisible();
  expect(scripts).toEqual([]);
  expect(problems).toEqual([]);
});

test("a page whose code cannot be fetched leaves the navigation usable", async ({ page }) => {
  await login(page, mydns.url);
  await page.route(/regles-.*\.js$/, (route) => route.abort());
  await page.getByRole("link", { name: "Règles" }).click();
  await expect(page.getByRole("alert")).toContainText("Impossible d’afficher ce contenu.");
  await open(page, "Appareils");
  await expect(page.getByRole("alert")).toHaveCount(0);

  await page.getByRole("link", { name: "Règles" }).click();
  await expect(page.getByRole("alert")).toBeVisible();
  await page.unroute(/regles-.*\.js$/);
  await page.getByRole("button", { name: "Recharger la page" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Règles" })).toBeVisible();
});

test("on a phone the content fits the screen and the menu opens from the header", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await login(page, mydns.url);
  for (const link of [
    "Requêtes DNS",
    "Statistiques",
    "Listes de blocage",
    "Règles",
    "Appareils",
    "Paramètres",
    "Tableau de bord",
  ]) {
    await page.getByRole("button", { name: "Ouvrir le menu" }).click();
    await page.getByRole("dialog").getByRole("link", { name: link }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("heading", { level: 1, name: link })).toBeInViewport({ ratio: 1 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth), link).toBe(390);
  }
  expect(problems).toEqual([]);
});

test("on a phone the query log shows each value in full", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await login(page, mydns.url);
  await page.goto(`${mydns.url}/requetes`);
  const domain = page.getByText("www.example", { exact: true }).first();
  await expect(domain).toBeVisible();
  const row = domain.locator("../..");
  await expect(row).toContainText("127.0.0.1");
  const cut = await row
    .locator("span")
    .evaluateAll((cells) =>
      cells
        .filter(
          (cell) =>
            cell.scrollWidth > cell.clientWidth && getComputedStyle(cell).display !== "inline",
        )
        .map((cell) => cell.textContent),
    );
  expect(cut).toEqual([]);
  expect(problems).toEqual([]);
});

test("the query log can be purged", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Requêtes DNS");
  await expect(page.getByText("www.example").first()).toBeVisible();
  const purge = page.getByRole("button", { name: "Purger les logs" });
  const dialog = page.getByRole("alertdialog", { name: "Purger les logs ?" });
  await purge.click();
  await dialog.getByRole("button", { name: "Annuler" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("www.example").first()).toBeVisible();
  await purge.click();
  await dialog.getByRole("button", { name: "Supprimer" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("www.example")).toHaveCount(0);
  expect(problems).toEqual([]);
});
