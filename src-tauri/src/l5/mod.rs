//! L5 命令层：#[tauri::command] 薄封装，前端可见的最小接口面。
//!
//! 依赖只向内：L0 + L4；不直接调 L1、不放业务逻辑/重试、不透传裸 JSON。
//! 命令面与前端 main.js 的 invoke 逐项对应；未接线项返回 info-insufficient。

pub mod commands;
// S1/v4（INV-06 / 工单 S1-v3 §6）：桌面形态命令在 Android 下换成同名同签名的桩模块，
// 使 generate_handler! 列表一份不用改，前端 invoke 也不会因命令不存在而白屏。
#[cfg(desktop)]
pub mod desktop_commands;
#[cfg(mobile)]
#[path = "desktop_commands_mobile.rs"]
pub mod desktop_commands;
pub mod music_commands;
pub mod outcome;
pub mod validate;
