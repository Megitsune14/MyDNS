//! DNS engine: UDP and TCP listeners, wire format, response cache, upstream
//! resolver and per-client rate limiting.
//!
//! Asks a filter function for a decision and hands finished queries to
//! a [`QuerySink`]. It never calls `db`. An answer waits until the sink took its
//! query, because every answered query must reach the query log.

mod cache;
mod engine;
mod server;
mod upstream;
pub mod wire;

pub use engine::{Answer, Engine, Filter, Forward, QueryEvent, QuerySink, Transport};
pub use server::Server;
pub use upstream::parse_address;
