# Three storage backends behind one trait

SQLite is the default because a Pi 3B should need nothing else running. We also support PostgreSQL, for people who already have a server, and MongoDB, for data that comes from the Node backend. `DB_BACKEND` picks one at startup, and the rest of the code only sees `Arc<dyn Storage>`: dynamic dispatch costs nanoseconds against a database round trip, and avoids a type parameter on every module.

## Consequences

- `Storage` methods take and return the types in `model`. Rows, documents and driver errors must not leave `db`.
- Every storage feature has to work on all three. `tests/storage.rs` runs the same contract on each: `pnpm rust:test` covers SQLite, `pnpm rust:test:db` covers all three.
- The MongoDB driver must keep supporting MongoDB 4.4: 4.4.18 is the last release that runs on the Pi 3B's ARMv8.0 cores.
- TLS uses `rustls` with `aws-lc-rs` everywhere. The MongoDB driver requires it, and this avoids linking a second crypto library.
