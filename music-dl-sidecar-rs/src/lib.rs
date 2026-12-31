//! `music-dl-sidecar` 的 Rust 重写：7 源 stdio CLI + playlist-link + search-server。
//!
//! 模块与 Go 源码一一对应：
//! `contract` ↔ internal/contract/contract.go、`registry` ↔ internal/registry/registry.go、
//! `quality` ↔ internal/registry/quality.go、`linkrules` ↔ internal/linkrules/{rules,detect}.go、
//! `providers` ↔ registry.Client 与 music-lib 端口、`commands` ↔ cmd/music-dl-sidecar/commands.go、
//! `search_server` ↔ cmd/music-dl-sidecar/search_server.go、`cli` ↔ cmd/music-dl-sidecar/main.go。

pub mod cli;
pub mod commands;
pub mod contract;
pub mod linkrules;
pub mod model;
pub mod providers;
pub mod quality;
pub mod registry;
pub mod search_server;

pub use cli::{run, run_in_process, CliOutcome};
pub use commands::execute;
