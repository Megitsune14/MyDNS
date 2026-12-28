#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
document=$(cargo run --quiet --locked --bin mydns -- openapi)
printf '%s\n' "$document" > packages/shared/openapi.json
pnpm --filter @mydns/shared run generate
