import type { NewRule, RuleType } from "@mydns/shared";
import { mutationOptions, queryOptions } from "@tanstack/react-query";
import { api } from "./http";

const RULES_KEY = ["rules"];

export const rulesQuery = (type: RuleType) =>
  queryOptions({
    queryKey: [...RULES_KEY, type],
    queryFn: ({ signal }) => api.GET("/api/v1/rules", { signal, params: { query: { type } } }),
  });

export const createRuleMutation = mutationOptions({
  mutationFn: (body: NewRule) => api.POST("/api/v1/rules", { body }),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => {
    void client.invalidateQueries({ queryKey: RULES_KEY });
  },
});

export const deleteRuleMutation = mutationOptions({
  mutationFn: (id: string) => api.DELETE("/api/v1/rules/{id}", { params: { path: { id } } }),
  onSuccess: (_data, _variables, _onMutateResult, { client }) => {
    void client.invalidateQueries({ queryKey: RULES_KEY });
  },
});
