import type { BlocklistSourcePatch, NewBlocklistSource } from "@mydns/shared";
import { mutationOptions, queryOptions, type QueryClient } from "@tanstack/react-query";
import { api } from "./http";

const BLOCKLISTS_KEY = ["blocklists"];

const invalidateBlocklists = (client: QueryClient) =>
  client.invalidateQueries({ queryKey: BLOCKLISTS_KEY });

export const blocklistSourcesQuery = queryOptions({
  queryKey: [...BLOCKLISTS_KEY, "sources"],
  queryFn: ({ signal }) => api.GET("/api/v1/blocklists/sources", { signal }),
});

export const blocklistStatusQuery = queryOptions({
  queryKey: [...BLOCKLISTS_KEY, "status"],
  queryFn: ({ signal }) => api.GET("/api/v1/blocklists/status", { signal }),
  refetchInterval: 5000,
});

export const syncBlocklistsMutation = mutationOptions({
  mutationFn: () => api.POST("/api/v1/blocklists/sync-all"),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => {
    void invalidateBlocklists(client);
  },
});

export const createBlocklistSourceMutation = mutationOptions({
  mutationFn: (body: NewBlocklistSource) => api.POST("/api/v1/blocklists/sources", { body }),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => invalidateBlocklists(client),
});

export const updateBlocklistSourceMutation = mutationOptions({
  mutationFn: ({ id, ...body }: BlocklistSourcePatch & { id: string }) =>
    api.PATCH("/api/v1/blocklists/sources/{id}", { params: { path: { id } }, body }),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => {
    void invalidateBlocklists(client);
  },
});

export const deleteBlocklistSourceMutation = mutationOptions({
  mutationFn: (id: string) =>
    api.DELETE("/api/v1/blocklists/sources/{id}", { params: { path: { id } } }),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => {
    void invalidateBlocklists(client);
  },
});
