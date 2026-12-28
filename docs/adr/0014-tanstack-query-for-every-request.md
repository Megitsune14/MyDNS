# TanStack Query for every request

Every HTTP request of the frontend goes through TanStack Query. `apps/frontend/src/api` has one file per resource, where each endpoint is a `queryOptions` or `mutationOptions` object that holds its key, its polling interval and what to refresh after a change. Components pass it to `useQuery` or `useMutation` and never write a key themselves.

## Consequences

- A call of the client returns the data of the answer or throws the server's message. `api/http.ts` adds the token, and logs out on a 401.
- A failed mutation shows its message in `ErrorNotice`, unless its `meta` sets `showsOwnError`, like the login form.
- Live queries are pushed over the WebSocket, so they stay in `stores/live.ts`.
