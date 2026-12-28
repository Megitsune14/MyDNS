import { defineConfig } from "oxfmt";

export default defineConfig({
  ignorePatterns: [
    "**/Cargo.toml",
    "**/routeTree.gen.ts",
    "packages/shared/openapi.json",
    "packages/shared/src/schema.ts",
  ],
});
