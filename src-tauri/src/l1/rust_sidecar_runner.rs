//! L1 Rust 进程内 sidecar runner：把「调用 Go 编译 sidecar」的接线重写为进程内 Rust 库调用。
//!
//! 重写前：`MusicDlSidecar` 经 `StdCommandRunner` 起 `music-dl-sidecar.exe` 子进程（该 exe
//! 由 `embedded_sidecar.rs` 的编译期字节注入编进主程序、运行期自释放），用 stdio 一行 JSON
//! 信封通信；重写后：同一 `CommandRunner` 端口由 `InProcessRunner` 实现，把相同的
//! `(program, args, timeout)` 参数交给 `music-dl-sidecar-rs::cli::run_in_process`，产出同样的
//! `ProcessOutcome`（stdout 一行 JSON / stderr 诊断 / exit code）。
//!
//! 由此：调用侧 `call()`、信封解析、`AppError::sidecar(code)` 映射、cookie 只传路径的契约不变；
//! `FakeRunner` 注入测试不变；`StdCommandRunner` 仅保留给独立 CLI 部署形态，生产装配不再
//! `Command::new` 任何 Go 二进制，也没有编译期字节注入与运行时自释放窗口。

use crate::l0::error::AppError;
use crate::l0::process::ProcessOutcome;
use super::process_runner::CommandRunner;

/// 进程内执行端口：无状态、无子进程、无需释放任何字节。
#[derive(Debug, Clone, Default)]
pub struct InProcessRunner;

impl CommandRunner for InProcessRunner {
    fn run(&self, program: &str, args: &[&str], timeout_ms: u64) -> Result<ProcessOutcome, AppError> {
        // program / timeout_ms 是旧进程形态的入参；进程内形态保留签名但不起子进程。
        // 契约差异如实登记：`CommandRunner` 注释承诺的 30s + taskkill 在进程内形态**无等价替代**
        // （没有可杀的子进程），超时只由 music-dl-sidecar-rs 的 HTTP Agent 承担
        // （connect 10s / read 30s / 整体 30s）；端点未配置时直接返回 generic/3，不进入网络路径。
        // 不伪造一个无法中断同步调用的假超时。见 docs/Go编译sidecar重写为Rust说明.md 第「超时语义」节。
        let _ = (program, timeout_ms);
        let argv: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let out = music_dl_sidecar_rs::cli::run_in_process(&argv);
        Ok(ProcessOutcome::new(out.stdout, out.stderr, out.exit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_process_runner_emits_one_line_envelope() {
        let out = InProcessRunner.run("rust://music-dl-sidecar-rs", &["version"], 30_000).expect("in-process ok");
        assert_eq!(out.exit_code, 0);
        assert!(out.success());
        assert_eq!(out.stdout.matches('\n').count(), 1);
        let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
        assert_eq!(v["ok"], true);
        assert_eq!(v["data"]["version"], "0.1.0");
    }

    #[test]
    fn in_process_runner_maps_usage_error_exit() {
        let out = InProcessRunner.run("rust://music-dl-sidecar-rs", &["search"], 30_000).expect("in-process outcome");
        assert_eq!(out.exit_code, 2);
        let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
        assert_eq!(v["error"]["code"], "usage");
        assert_eq!(v["error"]["exit"], 2);
    }

    #[test]
    fn in_process_runner_forwards_flags_without_cookie_value() {
        let out = InProcessRunner.run(
            "rust://music-dl-sidecar-rs",
            &["search", "--source", "qq", "--keyword", "晴天", "--cookie-file", "D:/cookies.json"],
            30_000,
        ).expect("in-process outcome");
        assert_eq!(out.exit_code, 3, "端点未配置时与上游网络失败同口径（generic/3）");
        assert!(!out.stdout.contains("MUSIC_U="));
        assert!(!out.stderr.contains("MUSIC_U="));
    }
}
