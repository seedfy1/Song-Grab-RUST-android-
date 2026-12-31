//! L2 端口层：只放 trait 签名与端口所需最小 DTO。
//!
//! 依赖只向内：本层只用 L0 DTO / `AppError` 与本层 DTO（见 `dto.rs`），
//! 不放具体实现、不放默认重试策略、不放档位阶梯、不 `Box<dyn>` 掩盖泛型。
//! 每个 trait 配 mock 契约测试（见 `traits.rs` 的 `tests`），使 L3 可脱离外部进程单测。

pub mod dto;
pub mod traits;
