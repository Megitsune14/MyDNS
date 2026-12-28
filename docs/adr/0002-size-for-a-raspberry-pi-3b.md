# Size everything for a Raspberry Pi 3B

The reference hardware is a Pi 3B: four Cortex-A53 cores at 1.2 GHz, 1 GB of RAM shared with the OS, and an SD card. We hold the backend to fixed targets on it, and every queue, cache and connection count is bounded to respect them.

The memory target applies to SQLite with the default settings and blocklists.

| Metric                                                   | Target           |
| -------------------------------------------------------- | ---------------- |
| Resident memory                                          | < 80 MB          |
| Cached or blocked answer, p99                            | < 1 ms           |
| Overhead added to a forwarded query, p99                 | < 1 ms           |
| Start to first DNS answer, with blocklist copies on disk | < 5 s            |
| CPU when idle                                            | < 2% of one core |
| Blocklist rebuild, with the latency targets still met    | At most one core |

## Consequences

- Log rows are written in batches, because one insert per query would wear out the SD card.
- SQLite spills large sorts to a file in `DATA_DIR`. In memory, grouping a busy log by domain took over 700 MB.
- CPU-heavy work, such as index builds and password hashing, runs in `spawn_blocking`.
- These are targets. No measurement on a Pi 3B is recorded yet.
