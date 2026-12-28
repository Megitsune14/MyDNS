# A Rust backend replaces the Node one

MyDNS has to run on a Raspberry Pi 3B, next to the OS in 1 GB of RAM, so we rewrote the Node backend in Rust and removed the old one instead of maintaining both. The [benchmarks](../benchmarks.md) compare the two.

## Consequences

- MongoDB data stays compatible: document shapes and bcrypt password hashes are unchanged. One index of the query log is replaced at the first start, to match the order of its pages. Sessions are not, so users log in again once.
- An installation that comes from Node must set `DB_BACKEND=mongodb`. With only `MONGODB_URI`, the backend starts on SQLite and logs a warning.
- We did not reproduce the wrong behaviour of the Node backend, such as cached answers whose TTL never decreased, or HTTP 500 for invalid input.
- Rule patterns use the `regex` crate, which runs in linear time but has no lookaround or backreferences. The API refuses a pattern it cannot compile, and one already stored is skipped with a warning.
