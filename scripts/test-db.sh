#!/usr/bin/env bash
set -euo pipefail

postgres=$(docker run --rm -d -P -e POSTGRES_PASSWORD=mydns postgres:16-alpine)
trap 'docker stop -t 1 "$postgres" ${mongo:-} >/dev/null' EXIT
mongo=$(docker run --rm -d -P "${MONGO_IMAGE:-mongo:4.4.18}" --wiredTigerCacheSizeGB 0.25)

until docker exec "$postgres" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; do sleep 0.5; done
until docker logs "$mongo" 2>&1 | grep -q "Waiting for connections"; do sleep 0.5; done

port() { docker port "$1" "$2" | head -1 | sed 's/.*://'; }
export TEST_DATABASE_URL="postgres://postgres:mydns@127.0.0.1:$(port "$postgres" 5432)/postgres"
export TEST_MONGODB_URI="mongodb://127.0.0.1:$(port "$mongo" 27017)/mydns"

cargo test --workspace --locked --test storage -- --include-ignored "$@"
