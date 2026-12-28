import { expect, test } from "@playwright/test";
import { login, select } from "./navigation";
import { MyDns } from "./server";

const mydns = new MyDns();
const WIDTH = 320;
const LOG_FLUSH_MS = 2500;
const LONG_DOMAIN = "telemetry.very-long-subdomain-name.metrics.analytics.example.com";

test.use({ viewport: { width: WIDTH, height: 568 }, isMobile: true, hasTouch: true });

test.beforeAll(async () => {
  await mydns.start();
  for (let i = 0; i < 30; i++) await mydns.resolve(i % 2 ? LONG_DOMAIN : "www.example");
  await new Promise((resolve) => setTimeout(resolve, LOG_FLUSH_MS));
});
test.afterAll(() => mydns.stop());

test("no page is wider than a small phone", async ({ page }) => {
  await login(page, mydns.url);
  for (const path of [
    "/",
    "/requetes",
    "/statistiques",
    "/listes",
    "/regles",
    "/appareils",
    "/parametres",
  ]) {
    await page.goto(mydns.url + path);
    await page.locator("h1").waitFor();
    await page.waitForLoadState("networkidle");
    expect(await page.evaluate(() => document.documentElement.scrollWidth), path).toBe(WIDTH);
  }
});

test("a rule with a long domain keeps its delete button on screen", async ({ page }) => {
  await login(page, mydns.url);
  await page.goto(`${mydns.url}/regles`);
  await page.getByLabel("Domaine / motif").fill(LONG_DOMAIN);
  await page.getByRole("button", { name: "Ajouter" }).tap();
  const remove = page.getByRole("button", { name: `Supprimer la règle ${LONG_DOMAIN}` });
  await expect(remove).toBeVisible();
  const box = await remove.boundingBox();
  expect((box?.x ?? WIDTH) + (box?.width ?? 0)).toBeLessThanOrEqual(WIDTH);
});

test("a device can be renamed without scrolling sideways", async ({ page }) => {
  await login(page, mydns.url);
  await page.goto(`${mydns.url}/appareils`);
  const rename = page.getByRole("button", { name: "Renommer 127.0.0.1" });
  await expect(rename).toBeInViewport({ ratio: 1 });
  await rename.tap();
  await expect(page.getByLabel("Alias")).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole("button", { name: "Sauver" })).toBeInViewport({ ratio: 1 });
  await page.getByLabel("Alias").fill("Téléphone");
  await page.getByRole("button", { name: "Sauver" }).tap();
  await expect(page.getByText("Téléphone")).toBeInViewport({ ratio: 1 });
});

test("long domains wrap in the query log without covering the next row", async ({ page }) => {
  await login(page, mydns.url);
  await page.goto(`${mydns.url}/requetes`);
  const domains = page.locator("[data-index]");
  await expect(domains.filter({ hasText: LONG_DOMAIN }).first()).toBeVisible();
  const overlaps = () =>
    domains.evaluateAll((rows) => {
      const boxes = rows.map((row) => row.getBoundingClientRect());
      return boxes.filter((a) => boxes.some((b) => a.top < b.top && a.bottom > b.top + 1)).length;
    });
  await expect.poll(overlaps).toBe(0);
  await select(page, "Trier", "Domaine, A à Z");
  await expect(page.locator("[data-index='0']")).toContainText(LONG_DOMAIN);
  await expect(page.locator("[data-index='1']")).toContainText(LONG_DOMAIN);
  await expect.poll(overlaps).toBe(0);
});

test("the calendar fills the screen and keeps its apply button visible", async ({ page }) => {
  await login(page, mydns.url);
  await page.goto(`${mydns.url}/statistiques`);
  await page.getByRole("button", { name: "Personnalisé" }).tap();
  await expect(page.getByRole("button", { name: "Appliquer" })).toBeInViewport({ ratio: 1 });
  const widths = await page
    .getByRole("gridcell")
    .getByRole("button")
    .evaluateAll((days) => days.map((day) => day.getBoundingClientRect().width));
  expect(Math.min(...widths)).toBeGreaterThan(30);
});

test("opening a form does not open the keyboard", async ({ page }) => {
  await login(page, mydns.url);
  await page.goto(`${mydns.url}/listes`);
  await page.getByRole("button", { name: "Ajouter" }).tap();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await expect.poll(() => dialog.evaluate((el) => el.contains(document.activeElement))).toBe(true);
  await expect(page.locator("input:focus")).toHaveCount(0);
});

test("a form stays reachable above the keyboard, and shows its error", async ({ page }) => {
  await login(page, mydns.url);
  await page.goto(`${mydns.url}/listes`);
  await page.getByRole("button", { name: "Ajouter" }).tap();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Nom").fill("Liste");
  await dialog.getByLabel("URL").fill("https://lists.example");
  await page.setViewportSize({ width: WIDTH, height: 300 });
  await page.route(/blocklists\/sources$/, (route) =>
    route.fulfill({ status: 500, json: { error: "Erreur interne du serveur" } }),
  );
  const submit = dialog.getByRole("button", { name: "Créer" });
  await submit.scrollIntoViewIfNeeded();
  await expect(submit).toBeInViewport({ ratio: 1 });
  await submit.tap();
  await expect(dialog.getByRole("alert")).toBeInViewport({ ratio: 1 });
});

test("the browser bar follows the theme, also after a reload", async ({ page }) => {
  await login(page, mydns.url);
  const bar = page.locator('meta[name="theme-color"]');
  const dark = (await bar.getAttribute("content")) ?? "";
  await page.getByRole("button", { name: "Changer de thème" }).tap();
  await expect(bar).not.toHaveAttribute("content", dark);
  const light = (await bar.getAttribute("content")) ?? "";
  await page.reload();
  await expect(bar).toHaveAttribute("content", light);
});
