# `lazyNamed` instead of `React.lazy`

`React.lazy` suspends on first render even when the code is already there, and React then keeps the fallback on screen for about 300 ms. Charts use `lazyNamed` from `src/lib/charts.ts`, which renders code that has already been fetched at once. TanStack Router loads the pages (see [0015](0015-tanstack-router-with-file-based-routes.md)).

## Consequences

- The loader of a route starts fetching its chart without waiting for it, so most navigations show no fallback.
- A failed prefetch is not reported. Rendering the chart tries again, and `LoadErrorBoundary` shows the error.
