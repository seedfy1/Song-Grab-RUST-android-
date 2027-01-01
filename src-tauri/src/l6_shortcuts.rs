//! L6 装配：OS 级全局快捷键注册。
//!
//! 依据 tauri-plugin-global-shortcut 官方 `Builder` / `GlobalShortcut::on_shortcut`
//! 与 Tauri v2 `Emitter#emit` 事件系统：每个快捷键一个独立闭包，只广播固定 action
//! 字符串，不把 `Shortcut` 的 Debug/Display 形态泄漏给前端做字符串匹配。
//!
//! `on_shortcut` 返回 Result；注册失败只记录、不阻断启动（快捷键被其它程序占用是
//! 运行期事实，不伪装成已生效）。`global_shortcut_state` 只返回声明清单，不等于注册成功。

#[cfg(desktop)]
use tauri::{AppHandle, Emitter};
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// 绑定表：OS 快捷键 → 前端动作名。与 `src/player.js` 的 `sg-global-shortcut` 监听一一对应。
/// 前 5 条为原有媒体/窗口动作；后 4 条补齐停止、音量、收藏（Apple HIG「不重定义标准
/// 快捷键」：统一 CommandOrControl+Alt 前缀，避开 Command-L / Command-F 等系统保留组合）。
/// 与 `GLOBAL_ACTIONS` / `SHORTCUT_ACTIONS` 由 `tests/test_shortcuts_static.py` 三方重放。
pub const SHORTCUT_BINDINGS: &[(&str, &str)] = &[
    ("CommandOrControl+Alt+P", "toggle-play"),
    ("CommandOrControl+Alt+Left", "previous"),
    ("CommandOrControl+Alt+Right", "next"),
    ("CommandOrControl+Alt+L", "desktop-lyric"),
    ("CommandOrControl+Alt+M", "mini-window"),
    ("CommandOrControl+Alt+S", "stop"),
    ("CommandOrControl+Alt+Up", "volume-up"),
    ("CommandOrControl+Alt+Down", "volume-down"),
    ("CommandOrControl+Alt+F", "favorite"),
];

pub const SHORTCUT_ACTIONS: &[&str] = &[
    "toggle-play", "previous", "next", "desktop-lyric", "mini-window",
    "stop", "volume-up", "volume-down", "favorite",
];

/// 在 `setup` 中调用。重复注册由插件自身去重；失败逐条留痕，不 panic、不 unwrap。
#[cfg(desktop)]
pub fn register_all(app: &AppHandle) -> usize {
    let gs = app.global_shortcut();
    let mut ok = 0usize;
    for (binding, action) in SHORTCUT_BINDINGS {
        match gs.on_shortcut(*binding, move |handle, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                let _ = handle.emit("sg-global-shortcut", *action);
            }
        }) {
            Ok(()) => ok += 1,
            Err(e) => eprintln!("全局快捷键 {} 注册失败：{}", binding, crate::l0::mask::mask_log(&e.to_string())),
        }
    }
    ok
}

/// 已注册数量（运行期事实），供 `setup` 留痕；与 `SHORTCUT_ACTIONS` 的声明数分开。
#[cfg(desktop)]
pub fn registered_count(app: &AppHandle) -> usize {
    SHORTCUT_BINDINGS
        .iter()
        .filter(|(b, _)| app.global_shortcut().is_registered(*b))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_and_actions_are_consistent() {
        assert_eq!(SHORTCUT_BINDINGS.len(), SHORTCUT_ACTIONS.len());
        for (_, a) in SHORTCUT_BINDINGS {
            assert!(SHORTCUT_ACTIONS.contains(a));
        }
        assert_eq!(SHORTCUT_ACTIONS.iter().collect::<std::collections::BTreeSet<_>>().len(),
                   SHORTCUT_ACTIONS.len());
    }

    #[test]
    fn every_binding_has_modifier_and_key() {
        for (b, _) in SHORTCUT_BINDINGS {
            assert!(b.contains('+') && b.contains("CommandOrControl"));
        }
    }
}
