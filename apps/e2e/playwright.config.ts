import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "tests",
  workers: 1,
  reporter: "list",
  outputDir: "../../target/e2e",
  use: {
    trace: "retain-on-failure",
    viewport: { width: 1280, height: 900 },
    locale: "fr-FR",
  },
});
