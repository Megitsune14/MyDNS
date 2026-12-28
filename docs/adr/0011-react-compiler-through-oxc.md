# React Compiler through its Rust port

React Compiler memoizes components at build time. We run it through `oxc-transform-react`, which does not need Babel, and accept that its support in `@vitejs/plugin-react` is experimental.

## Consequences

- Avoid components that read variables of an enclosing function. The compiler can move a `useState` initializer to module level, where those variables do not exist. Nothing reports it at build time, so run `pnpm test:e2e` after upgrading the compiler.
- `lazyNamed` opts out with `"use no memo"` for that reason. Without it, every chart fails to render.
- `QueriesPage` and `SourceList` opt out too, and `react/incompatible-library` is off for them: the compiler cannot memoize a component that uses TanStack Virtual, and these lists must stay virtualized.
- Set `compiler: { logDiagnostics: true }` in `vite.config.ts` to list the components it skips.
