//! MyDNS backend: a filtering DNS server with an HTTP API.
//!
//! `docs/adr` records the decisions behind its design.

pub mod api;
pub mod app;
pub mod blocklists;
pub mod config;
pub mod db;
pub mod dns;
pub mod filter;
pub mod limiter;
pub mod live;
pub mod model;
pub mod password;
pub mod workers;
