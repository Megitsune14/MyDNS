import type { PatternType } from "@mydns/shared";
import * as z from "zod/mini";

z.config({ jitless: true });

const REQUIRED = "Champ obligatoire";

const text = (max: number) => z.string().check(z.maxLength(max, `${max} caractères maximum`));
const requiredText = (max: number) => text(max).check(z.trim(), z.minLength(1, REQUIRED));

const integer = (min: number, max: number) => {
  const error = `Nombre entier entre ${min} et ${max}`;
  return z.coerce.number<string>(error).check(z.int(error), z.gte(min, error), z.lte(max, error));
};

export const loginSchema = z.object({
  username: z.string().check(z.minLength(1, REQUIRED)),
  password: z.string().check(z.minLength(1, REQUIRED)),
});

export const passwordSchema = z.object({
  currentPassword: z.string().check(z.minLength(1, REQUIRED)),
  newPassword: z.string().check(z.minLength(8, "8 caractères minimum")),
});

export const aliasSchema = z.object({ alias: text(100) });

export const sourceSchema = z.object({
  name: requiredText(100),
  url: z
    .url({ protocol: /^https?$/, error: "Adresse http:// ou https:// invalide" })
    .check(z.maxLength(2048, "2048 caractères maximum")),
});

const SOCKET_ADDRESS = /^(?:\[(?<ipv6>[^%\]]+)(?:%\d+)?\]|(?<ipv4>[^:]+)):(?<port>\d+)$/;
const port = z.coerce.number<string>().check(z.lte(65535));
const upstream = z.union([
  z.ipv4(),
  z.ipv6(),
  z.pipe(
    z.pipe(
      z.string(),
      z.transform((value) => SOCKET_ADDRESS.exec(value)?.groups),
    ),
    z.union([z.object({ ipv4: z.ipv4(), port }), z.object({ ipv6: z.ipv6(), port })]),
  ),
]);
const isUpstream = (value: string) => upstream.safeParse(value).success;

export const settingsSchema = z.object({
  upstreams: z
    .pipe(
      z.string(),
      z.transform((value) =>
        value
          .split(",")
          .map((item) => item.trim())
          .filter(Boolean),
      ),
    )
    .check(
      z.refine((list) => list.length > 0, "Au moins un serveur est nécessaire"),
      ({ value, issues }) => {
        const invalid = value.filter((item) => !isUpstream(item));
        if (invalid.length === 0) return;
        const message = `Adresse IP invalide : ${invalid.join(", ")}`;
        issues.push({ code: "custom", input: value, message });
      },
    ),
  logRetentionDays: integer(1, 365),
  rateLimitPerIp: integer(10, 1000),
});

const detectPatternType = (pattern: string, selected: PatternType): PatternType => {
  if (selected !== "exact") return selected;
  if (pattern.startsWith("/")) return "regex";
  return pattern.startsWith("*.") ? "wildcard" : "exact";
};

const DOMAIN: Record<PatternType, RegExp> = {
  exact: /^[^\s/*]+$/,
  wildcard: /^(?:\*\.)?[^\s/*]+$/,
  regex: /^/,
};

export const ruleSchema = z
  .pipe(
    z.object({
      type: z.enum(["allow", "deny"]),
      pattern: requiredText(253),
      patternType: z.enum(["exact", "wildcard", "regex"]),
      comment: text(500),
    }),
    z.transform((rule) => ({
      ...rule,
      patternType: detectPatternType(rule.pattern, rule.patternType),
      comment: rule.comment || null,
    })),
  )
  .check(
    z.refine(({ pattern, patternType }) => DOMAIN[patternType].test(pattern), {
      path: ["pattern"],
      error: "Domaine invalide",
    }),
  );
