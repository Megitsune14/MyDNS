import { createApiClient, type ErrorBody } from "@mydns/shared";

const TOKEN_KEY = "mydns_token";

export const getToken = (): string | null => {
  return localStorage.getItem(TOKEN_KEY);
};

export const setToken = (token: string): void => {
  localStorage.setItem(TOKEN_KEY, token);
};

export const clearToken = (): void => {
  localStorage.removeItem(TOKEN_KEY);
};

const LOGIN_PATH = "/api/v1/auth/login";

const isErrorBody = (body: unknown): body is ErrorBody =>
  typeof body === "object" && body !== null && "error" in body;

const errorMessage = (body: unknown): string => {
  if (!isErrorBody(body)) return "Erreur serveur";
  if (typeof body.error === "string") return body.error;
  const { formErrors, fieldErrors } = body.error;
  const fields = Object.entries(fieldErrors).map(([name, list]) => `${name} : ${list.join(", ")}`);
  return [...formErrors, ...fields].join(" · ") || "Erreur serveur";
};

export const api = createApiClient({
  baseUrl: window.location.origin,
  fetch: (request) => fetch(request),
  onRequest: ({ request }) => {
    const token = getToken();
    if (token) request.headers.set("Authorization", `Bearer ${token}`);
  },
  toError: ({ response, path, body }) => {
    if (response.status !== 401 || path === LOGIN_PATH) return new Error(errorMessage(body));
    clearToken();
    window.location.href = "/login";
    return new Error("Non autorisé");
  },
});
