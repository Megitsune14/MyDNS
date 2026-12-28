# Oxlint checks types and enforces our style

Oxlint is the only type checker: it runs with type-aware rules and type checking backed by `tsrs`, while `packages/shared` is emitted with `--noCheck`. Style choices are lint errors rather than review comments, and warnings fail the lint.

We ban comments, `switch`, non-arrow functions and class components. Oxlint has no built-in rule for the first three, so `tools/oxlint/plugin.mjs` provides them.

The rules include the `recommended` and `strict` presets of typescript-eslint, listed one by one because Oxlint has no presets. Native `alert`, `confirm` and `prompt` are banned: use a dialog or a message on the page.

## Consequences

- Setting `plugins` replaces the default list of Oxlint, so `oxc`, `typescript` and `unicorn` have to stay in it.
- A successful build does not mean the types are right. Run `pnpm lint`.
- Error boundaries such as `LoadErrorBoundary` stay classes, because React has no function equivalent. `react/prefer-function-component` allows them by default.
- With no comments in the code, the reason for a surprising choice belongs in an ADR.
