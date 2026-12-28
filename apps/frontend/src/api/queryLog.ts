import type { paths, QueryAction } from "@mydns/shared";
import { keepPreviousData, mutationOptions, queryOptions } from "@tanstack/react-query";
import { api } from "./http";

interface QueryLogFilters {
  domain: string;
  action: QueryAction | "";
  clientIp: string;
}

type LogParams = NonNullable<paths["/api/v1/queries"]["get"]["parameters"]["query"]>;

export type LogSort = NonNullable<LogParams["sort"]>;

export interface LogOrder {
  sort: LogSort;
  direction: NonNullable<LogParams["direction"]>;
}

const QUERY_LOG_KEY = ["query-log"];

const given = ({ domain, action, clientIp }: QueryLogFilters) => ({
  domain: domain || undefined,
  action: action || undefined,
  clientIp: clientIp || undefined,
});

export const queryLogQuery = ({
  page,
  order,
  ...filters
}: QueryLogFilters & { page: number; order: LogOrder }) =>
  queryOptions({
    queryKey: [...QUERY_LOG_KEY, { page, order, ...filters }],
    queryFn: ({ signal }) =>
      api.GET("/api/v1/queries", {
        signal,
        params: { query: { ...given(filters), ...order, page, limit: 50 } },
      }),
    refetchInterval: 10000,
    placeholderData: keepPreviousData,
  });

export const purgeQueryLogMutation = mutationOptions({
  mutationFn: () => api.DELETE("/api/v1/queries"),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => {
    void client.invalidateQueries({ queryKey: QUERY_LOG_KEY });
  },
});

export const exportQueryLogMutation = mutationOptions({
  mutationFn: async (filters: QueryLogFilters) => {
    const csv = await api.GET("/api/v1/queries/export", {
      params: { query: given(filters) },
      parseAs: "blob",
    });
    const url = URL.createObjectURL(csv);
    const a = document.createElement("a");
    a.href = url;
    a.download = "mydns-queries.csv";
    a.click();
    URL.revokeObjectURL(url);
  },
});
