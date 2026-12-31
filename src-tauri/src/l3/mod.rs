//! L3 领域层：纯 Rust 规则与语义，纯函数优先。
//!
//! 只依赖 L0 + L2 trait 抽象；禁 `tauri::` / `Command::new` / `reqwest` /
//! 非测试 `unwrap()` / `unsafe`；档位阶梯由 L1 / 上游 Go 包提供，本层只消费结果。

pub mod artist;
pub mod config_defaults;
pub mod failure;
pub mod naming;
pub mod normalize;
pub mod pick;
pub mod quality;
pub mod score;
pub mod source_norm;
pub mod state;
pub mod text;
