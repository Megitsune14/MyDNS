import type { DevicePatch } from "@mydns/shared";
import { keepPreviousData, mutationOptions, queryOptions } from "@tanstack/react-query";
import { api } from "./http";

const DEVICES_KEY = ["devices"];

export const devicesQuery = queryOptions({
  queryKey: [...DEVICES_KEY, "list"],
  queryFn: ({ signal }) => api.GET("/api/v1/devices", { signal }),
  refetchInterval: 30000,
});

export const deviceQuery = (id: string) =>
  queryOptions({
    queryKey: [...DEVICES_KEY, "detail", id],
    queryFn: ({ signal }) => api.GET("/api/v1/devices/{id}", { signal, params: { path: { id } } }),
  });

export const deviceQueryLogQuery = (id: string, page: number) =>
  queryOptions({
    queryKey: ["device-query-log", id, page],
    queryFn: ({ signal }) =>
      api.GET("/api/v1/devices/{id}/queries", {
        signal,
        params: { path: { id }, query: { page, limit: 50 } },
      }),
    refetchInterval: 15000,
    placeholderData: keepPreviousData,
  });

export const updateDeviceMutation = mutationOptions({
  mutationFn: ({ id, ...body }: DevicePatch & { id: string }) =>
    api.PATCH("/api/v1/devices/{id}", { params: { path: { id } }, body }),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => {
    void client.invalidateQueries({ queryKey: DEVICES_KEY });
  },
});
