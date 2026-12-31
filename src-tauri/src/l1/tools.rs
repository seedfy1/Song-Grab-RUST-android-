//! L1 工具解析：把裸程序名解析成本机可执行文件路径。
//!
//! 顺序：显式环境变量 `SONGGRAB_<名称>` → 随包目录（当前 exe 同目录 → bin 子目录 → binaries 子目录）
//! → PATH → 原样返回裸名。随包目录内候选名：`name.exe` → `name` → `name-<目标三元组>.exe`。
//! 只做定位，不判断工具能力；找不到时保留裸名交给子进程启动报错，错误照实上抛。

use std::env;
use std::path::{Path, PathBuf};

/// 随包外部工具名单：多源 CLI 已内嵌进主程序（embedded_sidecar.rs），
/// 不再有 externalBin 分发项，故为空。
pub const SIDECARS: [&str; 0] = [];

/// 环境变量键：`bili-fetch` → `SONGGRAB_BILI_FETCH`。
pub fn env_key(name: &str) -> String {
    format!(
        "SONGGRAB_{}",
        name.to_ascii_uppercase().replace(['-', '.'], "_")
    )
}

/// 编译期注入的目标三元组（tauri-build 写 `TAURI_ENV_TARGET_TRIPLE`）。
fn target_triple() -> Option<&'static str> {
    option_env!("TAURI_ENV_TARGET_TRIPLE").filter(|s| !s.is_empty())
}

/// 裸名候选顺序：`name.exe` → `name` → `name-<三元组>.exe`；已带扩展名的按原样。
fn candidate_names(name: &str) -> Vec<String> {
    if name.contains('.') {
        return vec![name.to_owned()];
    }
    let mut names = vec![format!("{name}.exe"), name.to_owned()];
    if let Some(triple) = target_triple() {
        names.push(format!("{name}-{triple}.exe"));
    }
    names
}

fn env_override(name: &str) -> Option<String> {
    let value = env::var_os(env_key(name))?;
    if value.is_empty() {
        return None;
    }
    Some(value.to_string_lossy().into_owned())
}

fn exe_dir() -> Option<PathBuf> {
    env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
}

fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.contains('\\') || name.contains('/') || name.contains(':') {
        return None;
    }
    for candidate in candidate_names(name) {
        let path = dir.join(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// 随包目录候选顺序（当前 exe 同目录在前，子目录在后）。
fn bundled_dirs(exe_dir: &Path) -> Vec<PathBuf> {
    vec![
        exe_dir.to_path_buf(),
        exe_dir.join("bin"),
        exe_dir.join("binaries"),
    ]
}

/// 按顺序在目录列表里找同名可执行文件。
fn find_in_dirs(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    for dir in dirs {
        if let Some(found) = find_in(dir, name) {
            return Some(found);
        }
    }
    None
}

/// 解析成可执行路径；找不到返回 None。
pub fn find_program(name: &str) -> Option<String> {
    if let Some(found) = env_override(name) {
        return Some(found);
    }
    if let Some(dir) = exe_dir() {
        if let Some(found) = find_in_dirs(&bundled_dirs(&dir), name) {
            return Some(found.to_string_lossy().into_owned());
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            if let Some(found) = find_in(&dir, name) {
                return Some(found.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// 默认 cookie 文件：程序目录（exe 同目录）下的 cookies.txt，存在才返回。
pub fn default_cookie_file() -> Option<PathBuf> {
    crate::l0::config::app_root()
        .ok()
        .map(|root| root.join("cookies.txt"))
        .filter(|path| path.is_file())
}

/// 网易云 cookie 文件：程序目录下的 netease_cookie.txt（与 B站 cookies.txt 分开，绝不混喂）。
/// 始终返回路径：文件不存在时回落环境变量/匿名。
pub fn netease_cookie_path() -> Option<PathBuf> {
    crate::l0::config::app_root()
        .ok()
        .map(|root| root.join("netease_cookie.txt"))
}

/// 解析成可执行路径；找不到时原样返回裸名。
pub fn resolve_program(name: &str) -> String {
    find_program(name).unwrap_or_else(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_key_normalizes_dash_and_dot() {
        assert_eq!(env_key("bili-fetch"), "SONGGRAB_BILI_FETCH");
        assert_eq!(env_key("netease-cli"), "SONGGRAB_NETEASE_CLI");
    }

    #[test]
    fn candidates_try_exe_suffix() {
        let names = candidate_names("ffprobe");
        assert_eq!(names.first().map(String::as_str), Some("ffprobe.exe"));
        assert_eq!(names.get(1).map(String::as_str), Some("ffprobe"));
        if let Some(triple) = target_triple() {
            assert!(names.contains(&format!("ffprobe-{triple}.exe")), "目标三元组后缀应作为候选");
        }
        assert_eq!(candidate_names("ffprobe.exe"), vec!["ffprobe.exe".to_owned()]);
    }

    #[test]
    fn bundled_dirs_cover_exe_dir_and_subdirs() {
        let dirs = bundled_dirs(Path::new("C:/app"));
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("C:/app"),
                PathBuf::from("C:/app/bin"),
                PathBuf::from("C:/app/binaries"),
            ]
        );
    }

    #[test]
    fn find_in_dirs_falls_through_to_binaries_subdir() {
        let base = std::env::temp_dir().join(format!("sg_tools_test_{}", std::process::id()));
        let sub = base.join("binaries");
        std::fs::create_dir_all(&sub).expect("mkdir");
        let file = sub.join("bili-fetch.exe");
        std::fs::write(&file, b"x").expect("write");
        let found = find_in_dirs(&bundled_dirs(&base), "bili-fetch");
        assert_eq!(found, Some(file));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sidecar_list_empty_after_embedded() {
        assert!(SIDECARS.is_empty());
    }

    #[test]
    fn env_override_wins() {
        let key = env_key("bili-fetch");
        env::set_var(&key, "C:/x/bili-fetch.exe");
        assert_eq!(resolve_program("bili-fetch"), "C:/x/bili-fetch.exe");
        env::remove_var(&key);
    }

    #[test]
    fn find_in_ignores_names_with_separator() {
        assert!(find_in(Path::new("C:/"), "bili-fetch").is_none());
    }

    #[test]
    fn netease_cookie_path_is_separate_from_bili_cookie() {
        let path = netease_cookie_path().expect("exe dir resolvable");
        assert_eq!(path.file_name().map(|n| n.to_string_lossy().into_owned()), Some("netease_cookie.txt".to_owned()));
        assert_ne!(path.file_name().map(|n| n.to_string_lossy().into_owned()), Some("cookies.txt".to_owned()));
    }
}
