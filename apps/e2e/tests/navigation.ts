import { expect, type Page } from "@playwright/test";
import { PASSWORD } from "./server";

export const login = async (page: Page, url: string) => {
  await page.goto(`${url}/login`);
  await page.getByLabel("Identifiant").fill("admin");
  await page.getByLabel("Mot de passe").fill(PASSWORD);
  await page.locator("button[type=submit]").click();
  await expect(page.getByRole("heading", { name: "Tableau de bord" })).toBeVisible();
};

export const open = async (page: Page, link: string, heading = link) => {
  await page.getByRole("link", { name: link }).first().click();
  await expect(page.getByRole("heading", { level: 1, name: heading })).toBeVisible();
};

export const select = async (page: Page, label: string, option: string) => {
  await page.getByLabel(label).click();
  await page.getByRole("option", { name: option }).click();
};
