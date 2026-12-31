//! L1 多源能力状态：Go 编译的 sidecar 已由 Rust 进程内实现取代。
//!
//! 重写前：把 Go 编译的 `music-dl-sidecar-x86_64-pc-windows-msvc.exe` 字节用 编译期字节注入宏
//! 编进主程序、运行期以临时文件原子改名方式自释放，随后经 `StdCommandRunner` 起子进程调用
//! （统一信封契约）。重写后：Go CLI 已由 `music-dl-sidecar-rs` 用 Rust 重写，生产装配走
//! `rust_sidecar_runner::InProcessRunner`，不再编译、不再释放、不再启动任何 Go 二进制；`MusicDlSidecar`
//! 的统一信封、退出码与「cookie 只传路径」契约逐字不变。
//!
//! 本模块只保留进程内装配标识与诊断文本。重写前的 `release_path` / `needs_write` /
//! `ensure_at` 释放 API 已删除，不保留永不调用的死代码伪装成兼容层。

/// 进程内实现标识：`InProcessRunner` 保留 program 入参以兼容旧调用契约，但不使用它。
pub const RUST_IN_PROCESS_PROGRAM: &str = "rust://music-dl-sidecar-rs";

/// 装配入口：返回进程内标识，不释放任何字节、不回落裸名、不依赖平台与程序目录写权限。
pub fn ensure_program() -> String {
    RUST_IN_PROCESS_PROGRAM.to_owned()
}

/// 诊断用：如实说明多源能力已由 Rust 进程内实现，跨平台可用，不打印字节或敏感路径。
pub fn status_text() -> String {
    "多源能力：已内嵌主程序（Rust 进程内实现）".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_is_in_process_marker() {
        assert_eq!(ensure_program(), RUST_IN_PROCESS_PROGRAM);
        assert!(RUST_IN_PROCESS_PROGRAM.starts_with("rust://"));
    }

    #[test]
    fn status_text_is_honest_about_rust_implementation() {
        assert!(status_text().starts_with("多源能力："));
        assert!(status_text().contains("Rust 进程内实现"));
    }
}
