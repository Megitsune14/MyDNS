import type { paths } from "@mydns/shared";
import { queryOptions } from "@tanstack/react-query";
import { api } from "./http";

type TimelineParams = NonNullable<paths["/api/v1/stats/timeline"]["get"]["parameters"]["query"]>;

export type StatsPeriod = NonNullable<TimelineParams["period"]>;
export type StatsRange = { period: StatsPeriod } | { from: string; to: string };

export const statsOverviewQuery = queryOptions({
  queryKey: ["stats", "overview"],
  queryFn: ({ signal }) => api.GET("/api/v1/stats/overview", { signal }),
  refetchInterval: 30000,
});

export const statsTimelineQuery = (range: StatsRange) =>
  queryOptions({
    queryKey: ["stats", "timeline", range],
    queryFn: ({ signal }) =>
      api.GET("/api/v1/stats/timeline", { signal, params: { query: range } }),
    refetchInterval: 60000,
  });

export const topDomainsQuery = (limit: number, range: StatsRange) =>
  queryOptions({
    queryKey: ["stats", "top-domains", limit, range],
    queryFn: ({ signal }) =>
      api.GET("/api/v1/stats/top/domains", { signal, params: { query: { ...range, limit } } }),
  });

export const topBlockedQuery = (limit: number) =>
  queryOptions({
    queryKey: ["stats", "top-blocked", limit],
    queryFn: ({ signal }) =>
      api.GET("/api/v1/stats/top/blocked", { signal, params: { query: { limit } } }),
    refetchInterval: 60000,
  });

export const topClientsQuery = (limit: number, range: StatsRange) =>
  queryOptions({
    queryKey: ["stats", "top-clients", limit, range],
    queryFn: ({ signal }) =>
      api.GET("/api/v1/stats/top/clients", { signal, params: { query: { ...range, limit } } }),
  });
