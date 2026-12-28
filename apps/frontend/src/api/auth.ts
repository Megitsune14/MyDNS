import type { Credentials, PasswordChange } from "@mydns/shared";
import { mutationOptions } from "@tanstack/react-query";
import { api, setToken } from "./http";

export const loginMutation = mutationOptions({
  mutationFn: (body: Credentials) => api.POST("/api/v1/auth/login", { body }),
  onSuccess: ({ token }) => setToken(token),
  networkMode: "always",
  meta: { showsOwnError: true },
});

export const changePasswordMutation = mutationOptions({
  mutationFn: (body: PasswordChange) => api.POST("/api/v1/settings/password", { body }),
});
