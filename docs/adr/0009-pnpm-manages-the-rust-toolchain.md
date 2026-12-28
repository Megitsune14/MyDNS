# pnpm manages the Rust toolchain and crates

`pnpm install` sets up both ecosystems: it installs the Rust version pinned in `rust-toolchain.toml` and fetches the crates in `Cargo.lock`. Contributors need one tool and no `rustup`. We accept that pnpm marks its cargo support as experimental, because a plain `cargo build` still works without it.

## Consequences

- `pnpm run` and `pnpm exec` use the pinned toolchain. Calling `cargo` directly uses whatever is on the `PATH`.
- To add a crate, run `pnpm add crate:<name>` in `apps/backend`, then `pnpm exec cargo check` to put `Cargo.lock` back in cargo's order.
- After editing `Cargo.toml` by hand, run `pnpm exec cargo check`. If it fails with `no matching package named ...`, run `pnpm add crate:<name>@<version>` for the crate you edited: `pnpm install` does not pick up the edit.
- `minimumReleaseAge` in `pnpm-workspace.yaml` keeps npm versions younger than 7 days out of the lockfile, but pnpm does not apply it to the crates in `Cargo.toml`. After `pnpm update`, check the release dates of the crates that changed in `Cargo.lock`.
