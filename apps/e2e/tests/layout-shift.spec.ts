import { expect, test, type Page } from "@playwright/test";
import { login } from "./navigation";
import { MyDns } from "./server";

const mydns = new MyDns();
const MAX_SHIFT = 0.005;
const API_DELAY_MS = 300;

test.beforeAll(async () => {
  await mydns.start();
  for (let i = 0; i < 60; i++) await mydns.resolve(`host${i}.example`);
  await new Promise((resolve) => setTimeout(resolve, 2500));
});
test.afterAll(() => mydns.stop());

declare global {
  interface Window {
    layoutShift: number;
  }
}

const prepare = async (page: Page) => {
  await login(page, mydns.url);
  await page.addInitScript(() => {
    window.layoutShift = 0;
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        if (!("value" in entry) || typeof entry.value !== "number") throw new Error("no value");
        window.layoutShift += entry.value;
      }
    }).observe({ type: "layout-shift", buffered: true });
  });
  await page.route("**/api/**", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, API_DELAY_MS));
    await route.continue().catch(() => {});
  });
};

const shift = (page: Page) => page.evaluate(() => window.layoutShift);

for (const [device, width, height] of [
  ["mobile", 390, 844],
  ["desktop", 1440, 900],
] as const) {
  test.describe(device, () => {
    test.use({ viewport: { width, height } });

    test("data arriving late moves nothing", async ({ page }) => {
      await prepare(page);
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
        await page.waitForTimeout(API_DELAY_MS * 3);
        expect(await shift(page), path).toBeLessThan(MAX_SHIFT);
      }
    });

    test("changing page keeps the pagination in place", async ({ page }) => {
      await prepare(page);
      await page.goto(`${mydns.url}/requetes`);
      const next = page.getByRole("button", { name: "Suivant" });
      await expect(next).toBeEnabled();
      await next.scrollIntoViewIfNeeded();
      const before = await next.boundingBox();
      await next.click();
      expect(await next.boundingBox()).toEqual(before);
      await expect(page.getByText("Page 2 / 2")).toBeVisible();
      await expect(next).toBeDisabled();
      expect(await next.boundingBox()).toEqual(before);
    });
  });
}
