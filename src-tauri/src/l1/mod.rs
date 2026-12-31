//! L1 适配层：把外部进程 / 稿件 JSON 归一成 L0 DTO；网易能力已纯 Rust 内置，
//! 多源 sidecar 已由 Go 编译子进程重写为 Rust 进程内实现（见 rust_sidecar_runner.rs）。
//!
//! 依赖只向内：只用 L0 + L2 trait；不放领域规则、不复制档位阶梯。
//! 生产装配不再 `Command::new`；`process_runner.rs` 的 `StdCommandRunner` 只保留给独立 CLI 部署形态。

pub mod bili;
pub mod embedded_sidecar;
pub mod bili_link;
pub mod bili_search;
pub mod flac_extract;
pub mod library_store;
pub mod lofty_adapter;
pub mod local_library;
pub mod metadata;
pub mod music_dl_sidecar;
pub mod netease_lyrics;
pub mod netease_resolve;
pub mod netease_search;
pub mod process_runner;
pub mod quality;
pub mod rust_sidecar_runner;
pub mod store;
pub mod stream_proxy;
pub mod tools;
pub mod ureq_downloader;
