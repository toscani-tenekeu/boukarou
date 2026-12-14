//! Boukarou: a free, self-hosted LXC container panel. This crate is the API server and the `boukarou`
//! command line, a drop-in replacement for the Bun/TypeScript server it was ported from.

pub mod auth;
pub mod bootstrap;
pub mod cli;
pub mod config;
pub mod db;
pub mod domains;
pub mod error;
pub mod http;
pub mod i18n;
pub mod images;
pub mod instances;
pub mod js;
pub mod lxd;
pub mod metrics;
pub mod routes;
pub mod server;
pub mod terminal;
