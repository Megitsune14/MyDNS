FROM --platform=$BUILDPLATFORM node:22-slim AS frontend

WORKDIR /app
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml tsconfig.base.json ./
COPY packages ./packages
COPY apps/frontend ./apps/frontend
RUN corepack enable \
    && pnpm install --frozen-lockfile --filter "@mydns/frontend..." \
    && pnpm --filter @mydns/shared run build \
    && pnpm --filter @mydns/frontend run build


FROM --platform=$BUILDPLATFORM rust:1.100.1-slim-bookworm AS backend

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates clang cmake libclang-dev python3-pip tzdata \
    && pip install --break-system-packages --no-cache-dir ziglang==0.15.2 cargo-zigbuild==0.25.1

WORKDIR /app
ARG TARGETARCH
RUN case "$TARGETARCH" in \
        amd64) echo x86_64-unknown-linux-musl ;; \
        arm64) echo aarch64-unknown-linux-musl ;; \
        arm) echo armv7-unknown-linux-musleabihf ;; \
        *) echo "unsupported architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac > /target \
    && rustup target add "$(cat /target)"

COPY Cargo.toml Cargo.lock ./
COPY apps/backend ./apps/backend
COPY bench/load ./bench/load
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target,id=mydns-target-$TARGETARCH \
    cargo zigbuild --release --locked --target "$(cat /target)" \
    && mkdir -p /out \
    && cp "target/$(cat /target)/release/mydns" "target/$(cat /target)/release/mydns-load" /out/


FROM scratch AS package

COPY --from=backend /out/mydns /mydns
COPY --from=frontend /app/apps/frontend/dist /www
COPY deploy/mydns.service deploy/mydns.env /


FROM scratch AS load

COPY --from=backend /out/mydns-load /mydns-load
ENTRYPOINT ["/mydns-load"]


FROM scratch

COPY --from=backend /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=backend /usr/share/zoneinfo /usr/share/zoneinfo
COPY --from=backend /out/mydns /mydns
COPY --from=frontend /app/apps/frontend/dist /www

ENV DATA_DIR=/data FRONTEND_DIR=/www
# Return freed memory right away. mimalloc peaks at 94 MB without these, 36 MB with.
ENV MIMALLOC_PURGE_DELAY=0 MIMALLOC_ARENA_EAGER_COMMIT=0
VOLUME /data
EXPOSE 53/udp 53/tcp 3000/tcp
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD ["/mydns", "healthcheck"]
ENTRYPOINT ["/mydns"]
