# Our own DNS wire format code

`dns/wire.rs` reads and writes packets directly instead of using `hickory-proto`. `Engine::answer` is synchronous, so blocked, cached and refused queries are answered inside the receive loop, and only a query that needs an upstream becomes a task.

## Consequences

- We own the parsing of untrusted packets. `hickory-proto` stays as a test dependency, to check our packets against an independent implementation.
- Nothing in `Engine::answer` may block or await.
