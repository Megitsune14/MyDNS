#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
docker build -t mydns-burst:v2 bench/burst
cp Cargo.toml Cargo.lock "$work/"
mkdir -p "$work/apps" "$work/bench"
cp -R apps/backend "$work/apps/"
cp -R bench/load "$work/bench/"
mkdir -p "$work/apps/backend/src/bin"
cp bench/burst/server.rs "$work/apps/backend/src/bin/netbench.rs"
patch -d "$work" -p1 <bench/burst/synthetic.patch
sed -n '/^FROM .*rust:.* AS backend/,/^COPY bench\/load/p' deploy/Dockerfile > "$work/Dockerfile"
cat >> "$work/Dockerfile" <<'BUILD'
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target,id=mydns-target-$TARGETARCH \
    cargo zigbuild --release --locked --target "$(cat /target)" --bin netbench --bin mydns-load \
    && cp target/$(cat /target)/release/netbench target/$(cat /target)/release/mydns-load /
FROM scratch
COPY --from=backend /netbench /mydns-load /
ENTRYPOINT ["/netbench"]
BUILD
docker build -t mydns-burst:server "$work"
