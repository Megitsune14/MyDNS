import { expect, test } from "vitest";
import type * as z from "zod/mini";
import {
  aliasSchema,
  loginSchema,
  passwordSchema,
  ruleSchema,
  settingsSchema,
  sourceSchema,
} from "./schemas";

const errors = (schema: z.ZodMiniType, value: unknown) =>
  schema.safeParse(value).error?.issues.map(({ path, message }) => `${path.join(".")}: ${message}`);

const SETTINGS = { upstreams: "1.1.1.1", logRetentionDays: "30", rateLimitPerIp: "100" };
const RULE = { type: "deny", pattern: "ads.example", patternType: "exact", comment: "" };

test("credentials are required and kept as typed", () => {
  expect(loginSchema.parse({ username: "admin", password: " " }).password).toBe(" ");
  expect(errors(loginSchema, { username: "", password: "" })).toEqual([
    "username: Champ obligatoire",
    "password: Champ obligatoire",
  ]);
  expect(errors(passwordSchema, { currentPassword: "a", newPassword: "1234567" })).toEqual([
    "newPassword: 8 caractères minimum",
  ]);
  expect(errors(passwordSchema, { currentPassword: "a", newPassword: "12345678" })).toBeUndefined();
});

test("an alias can be empty but not too long", () => {
  expect(errors(aliasSchema, { alias: "" })).toBeUndefined();
  expect(errors(aliasSchema, { alias: "a".repeat(101) })).toEqual([
    "alias: 100 caractères maximum",
  ]);
});

test("a blocklist needs a name and an http address", () => {
  const source = { name: " Liste ", url: "https://lists.example/hosts" };
  expect(sourceSchema.parse(source).name).toBe("Liste");
  expect(errors(sourceSchema, { ...source, name: "  " })).toEqual(["name: Champ obligatoire"]);
  expect(errors(sourceSchema, { ...source, url: "http://127.0.0.1:80/a" })).toBeUndefined();
  const longest = "https://lists.example/".padEnd(2048, "a");
  expect(errors(sourceSchema, { ...source, url: longest })).toBeUndefined();
  expect(errors(sourceSchema, { ...source, url: `${longest}a` })).toEqual([
    "url: 2048 caractères maximum",
  ]);
});

test.each(["", "invalide", "ftp://lists.example", "https://"])("%j is not a list URL", (url) => {
  expect(errors(sourceSchema, { name: "Liste", url })).toEqual([
    "url: Adresse http:// ou https:// invalide",
  ]);
});

test("settings are converted to what the API expects", () => {
  expect(settingsSchema.parse({ ...SETTINGS, upstreams: "1.1.1.1, 9.9.9.9:53," })).toEqual({
    upstreams: ["1.1.1.1", "9.9.9.9:53"],
    logRetentionDays: 30,
    rateLimitPerIp: 100,
  });
});

test.each(["", "0", "366", "1.5", "abc"])("%j is not a valid number of days", (value) => {
  expect(errors(settingsSchema, { ...SETTINGS, logRetentionDays: value })).toContain(
    "logRetentionDays: Nombre entier entre 1 et 365",
  );
});

test.each(["2606:4700:4700::1111", "[2606:4700:4700::1111]:53", "[fe80::1%5]:53", "1.1.1.1:65535"])(
  "%s is an upstream",
  (upstreams) => {
    expect(errors(settingsSchema, { ...SETTINGS, upstreams })).toBeUndefined();
  },
);

test.each([
  "1.1.1",
  "1.1.1.1.",
  "1.1.1.256",
  "1.1.1.1:65536",
  "1.1.1.1:",
  "dns.example",
  "[::1]",
  "::1]/[",
  "1.1.1.1 9.9.9.9",
])("%j is not an upstream", (upstreams) => {
  expect(errors(settingsSchema, { ...SETTINGS, upstreams: `1.1.1.1,${upstreams}` })).toEqual([
    `upstreams: Adresse IP invalide : ${upstreams}`,
  ]);
});

test("at least one upstream is needed", () => {
  expect(errors(settingsSchema, { ...SETTINGS, upstreams: "," })).toEqual([
    "upstreams: Au moins un serveur est nécessaire",
  ]);
});

test.each([
  ["ads.example", "exact", "exact"],
  ["*.ads.example", "exact", "wildcard"],
  ["ads.example", "wildcard", "wildcard"],
  ["/^ads\\./", "exact", "regex"],
  ["^ads .*", "regex", "regex"],
])("%s given as %s is a %s rule", (pattern, patternType, expected) => {
  expect(ruleSchema.parse({ ...RULE, pattern, patternType })).toEqual({
    type: "deny",
    pattern,
    patternType: expected,
    comment: null,
  });
});

test.each([
  ["", "regex", "Champ obligatoire"],
  ["ads example", "exact", "Domaine invalide"],
  ["ads.*.com", "wildcard", "Domaine invalide"],
  ["*.", "exact", "Domaine invalide"],
])("%j is refused as a %s rule", (pattern, patternType, message) => {
  expect(errors(ruleSchema, { ...RULE, pattern, patternType })).toEqual([`pattern: ${message}`]);
});
