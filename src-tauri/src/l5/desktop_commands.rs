//! L5 桌面形态命令层：Apple 式迷你窗口 / 桌面歌词浮窗 / 本地音乐 / 队列排序。
//!
//! 权威依据：
//! - Tauri v2 Window Management：`WebviewWindowBuilder`、`get_webview_window`、`Emitter`；
//!   Window Customization：`decorations:false` + `start_dragging`；
//!   Asset Protocol Scope：`app.security.assetProtocol.enable` + 运行时 `allow_directory`。
//! - Apple 音乐迷你播放器 / 网易云迷你模式 / Sylvakru ViewMode：窗口级缩放、置顶、
//!   去边框、拖拽区与位置持久化，而非只隐藏页面内元素。
//! - Media Session / SMTC：控制面只搬元数据与状态，不碰音频样本；WinRT `MediaPlayer`
//!   路径在本仓（WebView `<audio>` 输出）不可接管，故不伪造系统媒体中心集成。
//!
//! 薄封装：不注册窗口事件循环、不放业务逻辑、不直接碰 L1 网络适配器。

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::l0::config::app_root;
use crate::l1::local_library::{LocalLibraryAdapter, LocalTrackDto};
use crate::l5::outcome::CommandOutcome;
use crate::AppState;

/// Apple 式迷你窗口尺寸（逻辑像素）：封面卡片 + hover 浮现控制条。
pub const MINI_W: f64 = 360.0;
pub const MINI_H: f64 = 200.0;
pub const LYRIC_W: f64 = 820.0;
pub const LYRIC_H: f64 = 120.0;
pub const LYRIC_LABEL: &str = "desktop-lyric";
pub const MINI_STATE_FILE: &str = "mini_window.json";

/// 进入迷你态前的窗口快照，退出时按快照还原，不猜"默认大小"。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowSnapshot {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PersistedMiniPos {
    x: f64,
    y: f64,
}

/// 进程内迷你态标记与快照；跨启动只持久化位置，不持久化"是否处于迷你态"。
static MINI_ACTIVE: OnceLock<Mutex<bool>> = OnceLock::new();
static MINI_SAVED: OnceLock<Mutex<Option<WindowSnapshot>>> = OnceLock::new();

fn flag() -> &'static Mutex<bool> {
    MINI_ACTIVE.get_or_init(|| Mutex::new(false))
}
fn saved() -> &'static Mutex<Option<WindowSnapshot>> {
    MINI_SAVED.get_or_init(|| Mutex::new(None))
}
fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn pos_file() -> Option<PathBuf> {
    app_root().ok().map(|d| d.join(MINI_STATE_FILE))
}

fn read_pos() -> Option<PersistedMiniPos> {
    let p = pos_file()?;
    let text = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_pos(x: f64, y: f64) {
    if let Some(p) = pos_file() {
        match serde_json::to_string(&PersistedMiniPos { x, y }) {
            Ok(text) => {
                if let Err(e) = std::fs::write(p, text) {
                    eprintln!("迷你窗口位置保存失败：{}", crate::l0::mask::mask_log(&e.to_string()));
                }
            }
            Err(e) => eprintln!("迷你窗口位置序列化失败：{}", crate::l0::mask::mask_log(&e.to_string())),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MiniWindowState {
    pub active: bool,
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
}

/// 单项窗口设置失败逐条留痕并继续回滚，不吞错、不 panic。
fn best_effort(label: &str, r: tauri::Result<()>, errs: &mut Vec<String>) {
    if let Err(e) = r {
        errs.push(format!("{}：{}", label, crate::l0::mask::mask_log(&e.to_string())));
    }
}

/// 进入 Apple 式迷你态：缩小原生窗口、置顶、去边框、禁缩放、恢复上次位置。
/// 任一步失败都按进入前快照整体回滚，避免「窗口已缩成迷你态、flag 仍为 false、
/// 快照被迷你尺寸污染」的半状态（这正是点迷你模式看似没反应的结构性原因）。
#[tauri::command]
pub fn mini_window_enter(app: AppHandle) -> Result<MiniWindowState, String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "主窗口不存在".to_owned())?;
    let already = *lock(flag());
    if already {
        // 已在迷你态：不覆盖进入前的原始快照，避免重复进入后退出还原成迷你尺寸。
        let p = win.outer_position().map_err(|e| e.to_string())?.to_logical::<f64>(win.scale_factor().unwrap_or(1.0));
        return Ok(MiniWindowState { active: true, width: MINI_W, height: MINI_H, x: p.x, y: p.y });
    }
    let scale = win.scale_factor().unwrap_or(1.0);
    let phys = win.inner_size().map_err(|e| e.to_string())?;
    let logical = phys.to_logical::<f64>(scale);
    let p = win.outer_position().map_err(|e| e.to_string())?.to_logical::<f64>(scale);
    let snap = WindowSnapshot { width: logical.width, height: logical.height, x: p.x, y: p.y };
    let (x, y) = read_pos().map(|v| (v.x, v.y)).unwrap_or((p.x, p.y));
    let attempt: Result<(), String> = (|| {
        win.set_size(LogicalSize { width: MINI_W, height: MINI_H }).map_err(|e| e.to_string())?;
        win.set_always_on_top(true).map_err(|e| e.to_string())?;
        win.set_decorations(false).map_err(|e| e.to_string())?;
        win.set_resizable(false).map_err(|e| e.to_string())?;
        win.set_position(LogicalPosition { x, y }).map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = attempt {
        let mut errs = vec![e];
        best_effort("回滚尺寸", win.set_size(LogicalSize { width: snap.width, height: snap.height }), &mut errs);
        best_effort("回滚位置", win.set_position(LogicalPosition { x: snap.x, y: snap.y }), &mut errs);
        best_effort("回滚置顶", win.set_always_on_top(false), &mut errs);
        best_effort("回滚边框", win.set_decorations(true), &mut errs);
        best_effort("回滚缩放", win.set_resizable(true), &mut errs);
        for msg in &errs { eprintln!("迷你窗口进入失败：{}", msg); }
        return Err(format!("迷你窗口切换失败，已回滚：{}", errs.join("；")));
    }
    *lock(flag()) = true;
    *lock(saved()) = Some(snap);
    Ok(MiniWindowState { active: true, width: MINI_W, height: MINI_H, x, y })
}

/// 退出迷你态：按进入时的快照逐项还原；快照缺失时只还原形态，不伪造坐标。
/// 失败时保留 flag 与快照（窗口仍是迷你态，允许重试），不伪装成已退出。
#[tauri::command]
pub fn mini_window_exit(app: AppHandle) -> Result<MiniWindowState, String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "主窗口不存在".to_owned())?;
    if let Ok(p) = win.outer_position() {
        let scale = win.scale_factor().unwrap_or(1.0);
        let l = p.to_logical::<f64>(scale);
        write_pos(l.x, l.y);
    }
    let snap = lock(saved()).clone();
    let mut errs = Vec::new();
    best_effort("取消置顶", win.set_always_on_top(false), &mut errs);
    best_effort("恢复边框", win.set_decorations(true), &mut errs);
    best_effort("恢复缩放", win.set_resizable(true), &mut errs);
    if let Some(s) = &snap {
        best_effort("恢复尺寸", win.set_size(LogicalSize { width: s.width, height: s.height }), &mut errs);
        best_effort("恢复位置", win.set_position(LogicalPosition { x: s.x, y: s.y }), &mut errs);
    }
    if !errs.is_empty() {
        for msg in &errs { eprintln!("迷你窗口退出失败：{}", msg); }
        return Err(format!("迷你窗口退出失败，仍保持迷你态：{}", errs.join("；")));
    }
    *lock(flag()) = false;
    *lock(saved()) = None;
    Ok(MiniWindowState { active: false, width: 0.0, height: 0.0, x: 0.0, y: 0.0 })
}

/// 无边框窗口的拖拽入口：由 Rust 侧调用 `start_dragging`，不额外申请前端窗口权限。
#[tauri::command]
pub fn mini_window_drag(app: AppHandle) -> CommandOutcome {
    match app.get_webview_window("main") {
        Some(w) => match w.start_dragging() {
            Ok(()) => CommandOutcome::ok("mini_window_drag", "迷你窗口拖拽已启动"),
            Err(e) => CommandOutcome::failed("mini_window_drag", e.to_string()),
        },
        None => CommandOutcome::failed("mini_window_drag", "主窗口不存在"),
    }
}

/// 读真实窗口态（而非常量），供前端启动时把「原生窗口」与「页面 state」对齐。
#[tauri::command]
pub fn mini_window_state(app: AppHandle) -> MiniWindowState {
    let active = *lock(flag());
    let win = app.get_webview_window("main");
    let scale = win.as_ref().and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let size = win.as_ref().and_then(|w| w.inner_size().ok()).map(|p| p.to_logical::<f64>(scale));
    let pos = win.as_ref().and_then(|w| w.outer_position().ok()).map(|p| p.to_logical::<f64>(scale));
    MiniWindowState {
        active,
        width: size.map(|v| v.width).unwrap_or(MINI_W),
        height: size.map(|v| v.height).unwrap_or(MINI_H),
        x: pos.map(|v| v.x).unwrap_or(0.0),
        y: pos.map(|v| v.y).unwrap_or(0.0),
    }
}

/// 桌面歌词浮窗：独立置顶无边框透明窗口，加载同一前端的 `#desktop-lyric` 形态。
#[tauri::command]
pub fn desktop_lyric_toggle(app: AppHandle, enabled: Option<bool>) -> Result<CommandOutcome, String> {
    let want = enabled.unwrap_or_else(|| app.get_webview_window(LYRIC_LABEL).is_none());
    // 窗口态定向回写主窗口：浮窗自关闭 / 系统隐藏后，主窗口按钮与 state 不再残留。
    // 用 emit_to("main") 而不是 emit 广播，避免唤醒无关 webview。
    let notify = |app: &AppHandle, open: bool| {
        let _ = app.emit_to("main", "sg-desktop-lyric-state", open);
    };
    if let Some(w) = app.get_webview_window(LYRIC_LABEL) {
        if want {
            // 不强制 set_focus：显示歌词不应抢走用户正在输入的窗口焦点。
            w.show().map_err(|e| e.to_string())?;
        } else {
            w.hide().map_err(|e| e.to_string())?;
        }
        notify(&app, want);
        return Ok(CommandOutcome::ok("desktop_lyric_toggle",
            if want { "桌面歌词已显示" } else { "桌面歌词已隐藏" }.to_owned()));
    }
    if !want {
        notify(&app, false);
        return Ok(CommandOutcome::ok("desktop_lyric_toggle", "桌面歌词未开启"));
    }
    // 识别歌词窗口不依赖 URL hash：Tauri v2 的 WebviewUrl::App 对 fragment 的处理
    // 在不同前端协议下不保证保留，hash 一旦丢失前端就会把整个主界面装进歌词浮窗，
    // 表现为「白色方框、没有歌词、不能拖动」。改用官方 initialization_script 注入标记，
    // 在页面脚本执行前就确定窗口形态（Tauri v2 WebviewWindowBuilder 官方 API）。
    WebviewWindowBuilder::new(&app, LYRIC_LABEL, WebviewUrl::App("/index.html#desktop-lyric".into()))
        .title("桌面歌词")
        .inner_size(LYRIC_W, LYRIC_H)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .initialization_script("window.__SG_DESKTOP_LYRIC__ = true;")
        .build()
        .map_err(|e| e.to_string())?;
    notify(&app, true);
    Ok(CommandOutcome::ok("desktop_lyric_toggle", "桌面歌词浮窗已创建"))
}

#[tauri::command]
pub fn desktop_lyric_drag(app: AppHandle) -> CommandOutcome {
    match app.get_webview_window(LYRIC_LABEL) {
        Some(w) => match w.start_dragging() {
            Ok(()) => CommandOutcome::ok("desktop_lyric_drag", "歌词浮窗拖拽已启动"),
            Err(e) => CommandOutcome::failed("desktop_lyric_drag", e.to_string()),
        },
        None => CommandOutcome::failed("desktop_lyric_drag", "歌词浮窗不存在"),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricPush {
    pub text: String,
    pub index: i32,
    pub title: String,
    pub artist: String,
}

/// 主窗口把「当前歌词 + 高亮行」定向推送给歌词浮窗；不广播到其它 webview。
#[tauri::command]
pub fn desktop_lyric_sync(app: AppHandle, text: String, index: i32, title: String, artist: String) -> CommandOutcome {
    let payload = LyricPush { text, index, title, artist };
    match app.emit_to(LYRIC_LABEL, "sg-lyric-push", payload) {
        Ok(()) => CommandOutcome::ok("desktop_lyric_sync", "歌词已推送到浮窗"),
        Err(e) => CommandOutcome::failed("desktop_lyric_sync", e.to_string()),
    }
}

#[tauri::command]
pub fn desktop_lyric_state(app: AppHandle) -> bool {
    app.get_webview_window(LYRIC_LABEL)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false)
}

/// 扫描用户显式选择的本地目录；不枚举全盘，深度与数量由 L1 适配器限死。
#[tauri::command]
pub fn local_scan(dir: String) -> Result<Vec<LocalTrackDto>, String> {
    LocalLibraryAdapter.scan(&PathBuf::from(&dir)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn local_write_tags(path: String, title: String, artist: String, album: String) -> CommandOutcome {
    match LocalLibraryAdapter.write_tags(&PathBuf::from(&path), &title, &artist, &album) {
        Ok(()) => CommandOutcome::ok("local_write_tags", "标签已写回并回读校验"),
        Err(e) => CommandOutcome::failed("local_write_tags", e.to_string()),
    }
}

/// 运行时把用户选中的目录加入 asset 协议作用域，使 `convertFileSrc` 可用于 `<audio>`。
/// 静态 `tauri.conf.json` 的 scope 是基线；动态目录必须由这条命令显式放行。
#[tauri::command]
pub fn local_allow_dir(app: AppHandle, dir: String) -> CommandOutcome {
    let p = PathBuf::from(&dir);
    if !p.is_dir() {
        return CommandOutcome::failed("local_allow_dir", "目录不存在或不是文件夹");
    }
    match app.asset_protocol_scope().allow_directory(&p, true) {
        Ok(()) => CommandOutcome::ok("local_allow_dir", "目录已加入 asset 作用域"),
        Err(e) => CommandOutcome::failed("local_allow_dir", e.to_string()),
    }
}

/// 播放队列拖拽排序：按 id 数组重排 `PlayerState.queue`，保持当前曲目不变。
/// 与既有 `playlist_reorder` 同口径（集合一致才接受），避免静默丢曲目。
#[tauri::command]
pub fn queue_reorder(state: tauri::State<'_, AppState>, order: Vec<String>) -> CommandOutcome {
    use std::collections::BTreeSet;
    let mut p = state.player.lock().unwrap_or_else(|e| e.into_inner());
    let ids: Vec<String> = p.queue.iter().map(|t| t.id.clone()).collect();
    let valid = order.len() == ids.len()
        && order.iter().collect::<BTreeSet<_>>().len() == ids.len()
        && ids.iter().all(|i| order.contains(i));
    if !valid {
        return CommandOutcome::failed("queue_reorder", "顺序与队列曲目不一致，已拒绝重排");
    }
    let current = p.current().map(|t| t.id.clone());
    let mut by_id: std::collections::BTreeMap<String, crate::l0::library::TrackRef> =
        p.queue.drain(..).map(|t| (t.id.clone(), t)).collect();
    p.queue = order.iter().filter_map(|i| by_id.remove(i)).collect();
    if let Some(id) = current {
        p.index = p.queue.iter().position(|t| t.id == id);
    }
    CommandOutcome::ok("queue_reorder", "播放队列顺序已更新且当前曲目保持不变")
}

/// 全局快捷键注册表（诊断用）；实际注册在 L6 `setup` 中完成，本命令不假装已生效。
#[tauri::command]
pub fn global_shortcut_state() -> Vec<&'static str> {
    crate::l6_shortcuts::SHORTCUT_ACTIONS.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_size_is_small_and_lyric_is_a_bar() {
        // 同上：常量断言移入 const 块，消除 clippy::assertions_on_constants 警告。
        const { assert!(MINI_W < 500.0 && MINI_H < 300.0); };
        const { assert!(LYRIC_W > MINI_W && LYRIC_H < MINI_H); };
    }

    #[test]
    fn snapshot_roundtrip_via_json() {
        let s = WindowSnapshot { width: 1280.0, height: 800.0, x: 10.0, y: 20.0 };
        let t = serde_json::to_string(&s).expect("serialize");
        assert_eq!(serde_json::from_str::<WindowSnapshot>(&t).expect("parse"), s);
    }

    #[test]
    fn mini_state_starts_inactive() {
        assert!(!*lock(flag()));
    }
}
