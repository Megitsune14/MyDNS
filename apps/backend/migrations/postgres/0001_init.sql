CREATE TABLE settings (
    id TEXT PRIMARY KEY,
    upstreams TEXT NOT NULL,
    block_response TEXT NOT NULL,
    cache_max_entries BIGINT NOT NULL,
    cache_min_ttl BIGINT NOT NULL,
    cache_max_ttl BIGINT NOT NULL,
    log_retention_days BIGINT NOT NULL,
    log_blocked_only BOOLEAN NOT NULL,
    rate_limit_per_ip BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);

CREATE TABLE users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    created_at BIGINT NOT NULL
);

CREATE TABLE blocklist_sources (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    enabled BOOLEAN NOT NULL,
    format TEXT NOT NULL,
    schedule TEXT NOT NULL,
    last_sync_at BIGINT,
    last_sync_status TEXT NOT NULL,
    entry_count BIGINT NOT NULL
);

CREATE TABLE rules (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    pattern TEXT NOT NULL,
    pattern_type TEXT NOT NULL,
    comment TEXT,
    enabled BOOLEAN NOT NULL,
    priority BIGINT NOT NULL,
    created_at BIGINT NOT NULL
);

CREATE TABLE query_logs (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    time BIGINT NOT NULL,
    client_ip TEXT NOT NULL,
    client_mac TEXT,
    device_id TEXT,
    domain TEXT NOT NULL,
    qtype BIGINT NOT NULL,
    action TEXT NOT NULL,
    block_reason TEXT,
    response_time_ms BIGINT NOT NULL,
    upstream TEXT
);

CREATE INDEX query_logs_time ON query_logs (time, action, client_ip);
CREATE INDEX query_logs_client ON query_logs (client_ip, time);
CREATE INDEX query_logs_action ON query_logs (action, time);

CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    ip TEXT NOT NULL UNIQUE,
    mac TEXT,
    hostname TEXT,
    alias TEXT,
    first_seen BIGINT NOT NULL,
    last_seen BIGINT NOT NULL,
    query_count BIGINT NOT NULL,
    blocked_count BIGINT NOT NULL,
    tags TEXT NOT NULL
);

CREATE TABLE stats_hourly (
    id TEXT PRIMARY KEY,
    hour BIGINT NOT NULL UNIQUE,
    total_queries BIGINT NOT NULL,
    blocked_queries BIGINT NOT NULL,
    unique_clients BIGINT NOT NULL,
    top_domains TEXT NOT NULL,
    top_blocked TEXT NOT NULL,
    top_clients TEXT NOT NULL
);
