import { expect, test } from "@playwright/test";
import { login, open } from "./navigation";
import { MyDns } from "./server";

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

test("an unknown address opens the dashboard, or the login page when signed out", async ({
  page,
}) => {
  await page.goto(`${mydns.url}/requetes/inconnu`);
  await expect(page).toHaveURL(`${mydns.url}/login`);
  await login(page, mydns.url);
  for (const path of ["/inconnu", "/requetes/inconnu", "/login/inconnu", "/%E0%A4%A"]) {
    await page.goto(mydns.url + path);
    await expect(page).toHaveURL(`${mydns.url}/`);
    await expect(page.getByRole("heading", { level: 1, name: "Tableau de bord" })).toBeVisible();
  }
  expect(problems).toEqual([]);
});

test("a new page opens at the top, and going back restores the scroll", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 600 });
  await login(page, mydns.url);
  const scrollY = () => page.evaluate(() => window.scrollY);
  await page.evaluate(() => window.scrollTo(0, 200));
  await expect.poll(scrollY).toBe(200);
  await open(page, "Paramètres");
  await expect.poll(scrollY).toBe(0);
  await page.goBack();
  await expect(page.getByRole("heading", { level: 1, name: "Tableau de bord" })).toBeAttached();
  await expect.poll(scrollY).toBe(200);
  expect(problems).toEqual([]);
});
