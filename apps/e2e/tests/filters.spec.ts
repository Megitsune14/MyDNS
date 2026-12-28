import { expect, test, type Page } from "@playwright/test";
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

test("the query log can be narrowed to a client, and its filters cleared", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Requêtes DNS");
  const client = page.getByRole("combobox", { name: "Filtrer par client" });
  await client.fill("127");
  await page.getByRole("option", { name: "127.0.0.1" }).click();
  await expect(client).toHaveValue("127.0.0.1");
  await expect(page.getByText("ads.example").first()).toBeVisible();
  await page.getByPlaceholder("Filtrer par domaine…").fill("nothing-like-this");
  await page.getByRole("button", { name: "Rechercher" }).click();
  await expect(page.getByText("Aucun résultat")).toBeVisible();
  await page.getByRole("button", { name: "Effacer les filtres" }).click();
  await expect(client).toHaveValue("");
  await expect(page.getByPlaceholder("Filtrer par domaine…")).toHaveValue("");
  await expect(page.getByText("ads.example").first()).toBeVisible();
  expect(problems).toEqual([]);
});

test("the query log can be sorted and fits the screen", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Requêtes DNS");
  const domains = page.locator("span[title$='.example']");
  await page.getByRole("button", { name: "Domaine" }).click();
  await expect(domains.first()).toHaveText("ads.example");
  await page.getByRole("button", { name: /Domaine.*tri croissant/ }).click();
  await expect(domains.first()).toHaveText("www.example");
  await page.getByRole("button", { name: "Temps" }).click();
  await expect(page.getByRole("button", { name: /Temps.*tri décroissant/ })).toBeVisible();
  await expect(page.getByRole("button", { name: "Suivant" })).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBe(900);
  expect(problems).toEqual([]);
});

test("statistics can cover a chosen period", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Statistiques");
  await page.getByRole("tab", { name: "90 jours" }).click();
  await expect(page.getByText(/conservées 7 jours/)).toBeVisible();
  await expect(page.getByText("ads.example").first()).toBeVisible();
  await page.getByRole("button", { name: "Personnalisé" }).click();
  const calendar = page.getByRole("dialog", { name: "Choisir une période" });
  await calendar.getByRole("button", { name: /précédent/i }).click();
  const days = calendar.getByRole("gridcell").getByRole("button");
  await days.nth(2).click();
  await days.nth(5).click();
  await calendar.getByRole("button", { name: "Appliquer" }).click();
  await expect(page.getByText("Aucun domaine")).toBeVisible();
  await page.getByRole("tab", { name: "24 heures" }).click();
  await expect(page.getByText("ads.example").first()).toBeVisible();
  expect(problems).toEqual([]);
});

test("the theme button switches the theme and keeps it", async ({ page }) => {
  await login(page, mydns.url);
  const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  await page.getByRole("button", { name: "Changer de thème" }).click();
  await expect.poll(theme).toBe("light");
  await page.reload();
  await expect.poll(theme).toBe("light");
  expect(problems).toEqual([]);
});

test("every setting fits the screen", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 768 });
  await login(page, mydns.url);
  await open(page, "Paramètres");
  await expect(page.getByText("Requêtes totales")).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBe(768);
  expect(problems).toEqual([]);
});

test("field errors move nothing", async ({ page }) => {
  await login(page, mydns.url);
  await open(page, "Paramètres");
  const save = page.getByRole("button", { name: "Sauvegarder" });
  const flush = page.getByRole("button", { name: "Vider le cache DNS" });
  await expect(page.getByLabel(/Rétention/)).not.toHaveValue("");
  const before = [await save.boundingBox(), await flush.boundingBox()];
  await page.getByLabel(/Rétention/).fill("400");
  await page.getByRole("button", { name: "Changer le mot de passe" }).click();
  await page.getByLabel(/Rétention/).press("Enter");
  await expect(page.getByRole("alert")).toHaveCount(3);
  expect([await save.boundingBox(), await flush.boundingBox()]).toEqual(before);
  expect(problems).toEqual([]);
});

test("a long list of sources scrolls in its card and only draws what is visible", async ({
  page,
}) => {
  await login(page, mydns.url);
  await page.route(/blocklists\/sources$/, (route) =>
    route.fulfill({
      json: Array.from({ length: 300 }, (_, index) => ({
        _id: String(index),
        name: `Liste ${index}`,
        url: `https://lists.example/${index}`,
        enabled: true,
        format: "domains",
        lastSyncAt: null,
        lastSyncStatus: "ok",
        entryCount: index,
        schedule: "daily",
      })),
    }),
  );
  await open(page, "Listes de blocage");
  await expect(page.getByText("Liste 0", { exact: true })).toBeVisible();
  expect(await page.getByRole("switch").count()).toBeLessThan(30);
  expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBe(900);
  await page.getByText("Liste 0", { exact: true }).hover();
  await page.mouse.wheel(0, 100_000);
  await expect(page.getByText("Liste 299", { exact: true })).toBeInViewport({ ratio: 1 });
  expect(problems).toEqual([]);
});

test("a light theme is applied before the scripts run", async ({ page }) => {
  await login(page, mydns.url);
  await page.getByRole("button", { name: "Changer de thème" }).click();
  const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  await expect.poll(theme).toBe("light");
  await page.route(/\.js$/, (route) => route.abort());
  await page.reload();
  expect(await theme()).toBe("light");
  await expect(page.locator("#root")).toBeEmpty();
});

const smallControls = (page: Page, size: number) =>
  page.locator("button:visible, a:visible").evaluateAll(
    (controls, reach) =>
      controls
        .filter((control) => {
          control.scrollIntoView({ block: "center" });
          const box = control.getBoundingClientRect();
          const x = box.x + box.width / 2;
          const y = box.y + box.height / 2;
          const isHit = (dx: number, dy: number) =>
            control.contains(document.elementFromPoint(x + dx, y + dy));
          return ![
            isHit(-reach, 0),
            isHit(reach - 1, 0),
            isHit(0, -reach),
            isHit(0, reach - 1),
          ].every(Boolean);
        })
        .map((control) => control.ariaLabel ?? control.textContent),
    size / 2,
  );

for (const [device, size, options] of [
  ["a mouse", 40, { viewport: { width: 1280, height: 900 } }],
  ["a finger", 44, { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true }],
] as const) {
  test.describe(device, () => {
    test.use(options);

    test(`every button and link of a page offers ${size} pixels to ${device}`, async ({ page }) => {
      await page.route(/\/rules\?/, (route) =>
        route.fulfill({
          json: [
            {
              _id: "0123456789abcdef01234567",
              type: "deny",
              pattern: "ads.example",
              patternType: "exact",
              comment: null,
              enabled: true,
              priority: 0,
              createdAt: "2026-01-01T00:00:00.000Z",
            },
          ],
        }),
      );
      await login(page, mydns.url);
      for (const [path, control] of [
        ["/", "Changer de thème"],
        ["/requetes", "Rechercher"],
        ["/statistiques", "Personnalisé"],
        ["/listes", "Supprimer la liste Locale"],
        ["/regles", "Supprimer la règle ads.example"],
        ["/appareils", "Renommer 127.0.0.1"],
        ["/parametres", "Sauvegarder"],
      ] as const) {
        await page.goto(mydns.url + path);
        await expect(page.getByRole("button", { name: control })).toBeVisible();
        expect(await smallControls(page, size), path).toEqual([]);
      }
      expect(problems).toEqual([]);
    });
  });
}

test("a long device name stays inside its page", async ({ page }) => {
  const alias = "Portable_du_salon_".repeat(5);
  await page.setViewportSize({ width: 390, height: 844 });
  await login(page, mydns.url);
  await page.route(/\/devices\/[^/]+$/, async (route) => {
    const response = await route.fetch();
    const device: unknown = await response.json();
    await route.fulfill({ json: Object.assign({}, device, { alias }) });
  });
  await page.goto(`${mydns.url}/appareils`);
  await page.getByRole("link", { name: "Voir 127.0.0.1" }).click();
  await expect(page.getByRole("heading", { level: 1, name: alias })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
  expect(problems).toEqual([]);
});

for (const [length, alias] of [
  ["short", "Portable"],
  ["long", "Portable du salon ".repeat(4).trim()],
] as const) {
  test(`renaming a device with a ${length} name moves nothing`, async ({ page }) => {
    await login(page, mydns.url);
    await page.route(/\/devices$/, async (route) => {
      const response = await route.fetch();
      const devices: unknown = await response.json();
      const device: unknown = Array.isArray(devices) ? devices[0] : undefined;
      await route.fulfill({ json: [Object.assign({}, device, { alias })] });
    });
    await open(page, "Appareils");
    const row = page.getByRole("row", { name: /127\.0\.0\.1/ });
    const rename = row.getByRole("button", { name: `Renommer ${alias}` });
    await expect(rename).toBeVisible();
    const before = await row.boundingBox();
    await rename.click();
    await expect(row.getByRole("textbox")).toHaveValue(alias);
    expect(await row.boundingBox()).toEqual(before);
    expect(problems).toEqual([]);
  });
}

test("statistics that fail to load say so", async ({ page }) => {
  await login(page, mydns.url);
  await page.route(/\/stats\/(timeline|top)/, (route) => route.abort());
  await page.goto(`${mydns.url}/statistiques`);
  await expect(page.getByText("Impossible d’afficher ce contenu.")).toHaveCount(3);
});

test.describe("a phone on its side", () => {
  test.use({ viewport: { width: 667, height: 375 }, hasTouch: true, isMobile: true });

  test("the calendar fits the width of the screen", async ({ page }) => {
    await login(page, mydns.url);
    await page.goto(`${mydns.url}/statistiques`);
    await page.getByRole("button", { name: "Personnalisé" }).click();
    const calendar = page.getByRole("dialog", { name: "Choisir une période" });
    await expect(calendar).toBeVisible();
    const box = await calendar.boundingBox();
    expect(box?.x).toBeGreaterThanOrEqual(0);
    expect((box?.x ?? 0) + (box?.width ?? 0)).toBeLessThanOrEqual(667);
  });
});
