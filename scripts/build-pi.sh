#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
for platform in linux/arm64 linux/arm/v7; do
    name=$([ "$platform" = linux/arm64 ] && echo aarch64 || echo armv7)
    rm -rf "dist/mydns-$name"
    docker build --platform "$platform" -f deploy/Dockerfile --target package -o "dist/mydns-$name" .
    COPYFILE_DISABLE=1 tar -C dist -czf "dist/mydns-$name.tar.gz" "mydns-$name"
    echo "dist/mydns-$name.tar.gz"
done
