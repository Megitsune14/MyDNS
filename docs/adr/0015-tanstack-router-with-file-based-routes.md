# TanStack Router with file-based routes

Each file in `apps/frontend/src/routes` is a page. TanStack Router replaces React Router because it checks the types of links and route parameters. It is not faster: the first load carries 12 kB more gzipped JavaScript, and changing page takes the same time.

## Consequences

- `@tanstack/router-plugin` writes `src/routeTree.gen.ts` during `pnpm dev:frontend` and `pnpm build`. Commit it: `pnpm lint` checks types before anything is built. Oxlint and oxfmt ignore it.
- `_app.tsx` checks the login and draws the layout around the pages in `_app/`.
- The plugin puts each page in its own chunk. `codeSplitGroupings: []` keeps the login page, the layout and the dashboard in the main one, so the first screen needs no extra request. Do not export a page component: that also moves it to the main chunk.
- Declare the component above `Route`. It is a `const`, so an unsplit route cannot refer to it earlier.
- `src/main.tsx` renders once the router has loaded the first page, so no loading message flashes.
- Links fetch the code of their page on hover, focus or touch. If opening the page fails too, for example after a server upgrade, the router reloads the browser page once, then shows `LoadError`.
- The plugin splits route files with Babel, at build time only. The React Compiler still runs without it ([0011](0011-react-compiler-through-oxc.md)).
