//! L0 基础设施层：DTO / 领域错误 / 配置 / 遮罩 / 子进程骨架。
//!
//! 依赖只向内：本层不引用 `tauri`、不定义 trait、不放领域规则、不接适配器。
//! 按《指导》§8.2 七类失败模式自律，详见同 crate 根的 `RUST_RULES.md`。

pub mod config;
pub mod dto;
pub mod error;
pub mod library;
pub mod mask;
pub mod process;
pub mod source_catalog;
pub mod android_log;
