export { cn } from "cn";

const numberFormatter = new Intl.NumberFormat("fr-FR");
const pluralRules = new Intl.PluralRules("fr-FR");
const dateFormatter = new Intl.DateTimeFormat("fr-FR", {
  dateStyle: "short",
  timeStyle: "medium",
});
const dayFormatter = new Intl.DateTimeFormat("fr-FR", { dateStyle: "long" });
const timeFormatter = new Intl.DateTimeFormat("fr-FR", { timeStyle: "medium" });

export const formatNumber = (n: number): string => numberFormatter.format(n);

export const formatCount = (n: number, one: string, other: string): string =>
  `${formatNumber(n)} ${pluralRules.select(n) === "one" ? one : other}`;

export const splitSourceUrl = (url: string): { folder: string; file: string } => {
  const { protocol, host, pathname, search } = new URL(url);
  const fileStart = pathname.lastIndexOf("/") + 1;
  return {
    folder: `${protocol}//${host}${pathname.slice(0, fileStart)}`,
    file: `${pathname.slice(fileStart)}${search && "?…"}`,
  };
};

export const formatDate = (iso: string): string => dateFormatter.format(new Date(iso));

export const formatDay = (iso: string): string => dayFormatter.format(new Date(iso));

export const formatTime = (iso: string): string => timeFormatter.format(new Date(iso));

export const formatUptime = (seconds: number): string => {
  const d = Math.floor(seconds / 86400);
  const h = Math.floor((seconds % 86400) / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  if (d > 0) return `${d}j ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${m}m`;
};

export const formatBytes = (bytes: number): string => {
  if (bytes < 1024) return `${bytes} o`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} Ko`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} Mo`;
};
