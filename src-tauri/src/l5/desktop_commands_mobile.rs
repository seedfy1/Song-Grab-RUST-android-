//! L5 移动端命令桩（S1/v4 · INV-06 / 工单 S1-v3 §6）。
//!
//! `l5/mod.rs` 用 `#[cfg(mobile)] #[path=...]` 把 `desktop_commands` 指到本文件，
//! 使 `lib.rs` 的 `use l5::desktop_commands::*;` 与 `generate_handler![]` 列表
//! **一份都不用改**：命令面在 Android 下仍然存在，不会因命令缺失而白屏。
//! 每个桩与桌面版同名、参数名一致（Tauri 命令按名匹配前端 invoke 的 key），
//! 返回明确的"不可用"而非静默成功，符合 INV-10 如实报错口径。
//! 桌面专用 API（menu/tray/global-shortcut/窗口去边框与拖拽）一律不在此文件出现。

use serde::Serialize;

use crate::l5::outcome::CommandOutcome;

const UNAVAILABLE: &str = "Android 端不提供桌面形态能力（info-insufficient）";

fn denied(cmd: &'static str) -> CommandOutcome {
    CommandOutcome::failed(cmd, UNAVAILABLE.to_owned())
}

/// 与桌面版 `desktop_commands::MiniWindowState` 形状一致（camelCase 不变），
/// 供前端启动时读取窗口态；Android 无迷你窗口，恒为非激活态。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MiniWindowState {
    pub active: bool,
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
}

fn mini_state() -> MiniWindowState {
    MiniWindowState { active: false, width: 0.0, height: 0.0, x: 0.0, y: 0.0 }
}

#[tauri::command]
pub fn mini_window_enter(_app: tauri::AppHandle) -> Result<MiniWindowState, String> {
    Err(UNAVAILABLE.to_owned())
}

#[tauri::command]
pub fn mini_window_exit(_app: tauri::AppHandle) -> Result<MiniWindowState, String> {
    Err(UNAVAILABLE.to_owned())
}

#[tauri::command]
pub fn mini_window_drag(_app: tauri::AppHandle) -> CommandOutcome {
    denied("mini_window_drag")
}

#[tauri::command]
pub fn mini_window_state(_app: tauri::AppHandle) -> MiniWindowState {
    mini_state()
}

#[tauri::command]
pub fn desktop_lyric_toggle(_app: tauri::AppHandle, _enabled: Option<bool>) -> Result<CommandOutcome, String> {
    Err(UNAVAILABLE.to_owned())
}

#[tauri::command]
pub fn desktop_lyric_drag(_app: tauri::AppHandle) -> CommandOutcome {
    denied("desktop_lyric_drag")
}

#[tauri::command]
pub fn desktop_lyric_sync(
    _app: tauri::AppHandle,
    _text: String,
    _index: i32,
    _title: String,
    _artist: String,
) -> CommandOutcome {
    denied("desktop_lyric_sync")
}

#[tauri::command]
pub fn desktop_lyric_state(_app: tauri::AppHandle) -> bool {
    false
}

#[tauri::command]
pub fn local_scan(_dir: String) -> Result<Vec<String>, String> {
    Err(UNAVAILABLE.to_owned())
}

#[tauri::command]
pub fn local_write_tags(_path: String, _title: String, _artist: String, _album: String) -> CommandOutcome {
    denied("local_write_tags")
}

#[tauri::command]
pub fn local_allow_dir(_app: tauri::AppHandle, _dir: String) -> CommandOutcome {
    denied("local_allow_dir")
}

#[tauri::command]
pub fn queue_reorder(_state: tauri::State<'_, crate::AppState>, _order: Vec<String>) -> CommandOutcome {
    denied("queue_reorder")
}

/// 声明清单仍由 L6 常量提供（工单要求"SHORTCUT_ACTIONS 常量保留给命令面"）；
/// 返回它不等于"已注册"，与桌面版语义一致。
#[tauri::command]
pub fn global_shortcut_state() -> Vec<&'static str> {
    crate::l6_shortcuts::SHORTCUT_ACTIONS.to_vec()
}
