import type { SettingsPatch } from "@mydns/shared";
import { mutationOptions, queryOptions } from "@tanstack/react-query";
import { api } from "./http";

export const settingsQuery = queryOptions({
  queryKey: ["settings"],
  queryFn: ({ signal }) => api.GET("/api/v1/settings", { signal }),
});

export const systemInfoQuery = queryOptions({
  queryKey: ["system-info"],
  queryFn: ({ signal }) => api.GET("/api/v1/system/info", { signal }),
  refetchInterval: 30000,
});

export const updateSettingsMutation = mutationOptions({
  mutationFn: (body: SettingsPatch) => api.PATCH("/api/v1/settings", { body }),
  onSuccess: (_data, _variables, _onMutateResult, { client }) =>
    client.invalidateQueries({ queryKey: settingsQuery.queryKey }),
});

export const flushCacheMutation = mutationOptions({
  mutationFn: () => api.POST("/api/v1/system/cache/flush"),
});
