//! L1 共同进程抽象：把「怎么起子进程 / 怎么超时 / 怎么收输出」集中在一处。
//!
//! 只有 `StdCommandRunner` 里出现 `Command::new`（L1 唯一允许点）；
//! 各适配器只依赖 `CommandRunner` trait，测试时注入 `FakeRunner`，不碰真实进程。

use std::collections::VecDeque;
use std::cell::RefCell;
use std::io::Read;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use crate::l0::error::AppError;
use crate::l0::process::{exit_code, ProcessOutcome};

/// 子进程执行端口：适配器只认这个签名，不直接碰 std::process。
pub trait CommandRunner {
    /// `timeout_ms = 0` 表示不设超时；非零超时到点杀进程并返回 `Process{exit:-1}`。
    fn run(
        &self,
        program: &str,
        args: &[&str],
        timeout_ms: u64,
    ) -> Result<ProcessOutcome, AppError>;
}

/// 真实进程实现：std 标准库，零新增 crate；轮询 `try_wait` 实现超时。
pub struct StdCommandRunner {
    pub poll_interval_ms: u64,
}

impl Default for StdCommandRunner {
    fn default() -> Self {
        Self { poll_interval_ms: 20 }
    }
}

impl CommandRunner for StdCommandRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        timeout_ms: u64,
    ) -> Result<ProcessOutcome, AppError> {
        let mut cmd = std::process::Command::new(program);
        cmd.args(args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        // 静默执行：不弹控制台窗口（CREATE_NO_WINDOW）。
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);

        let mut child = cmd.spawn()?;
        // 等待期间必须持续读管道：stdout/stderr 已 piped，不读会写满缓冲互锁到超时。
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let out_reader = std::thread::spawn(move || read_all(stdout_pipe));
        let err_reader = std::thread::spawn(move || read_all(stderr_pipe));
        let deadline = if timeout_ms == 0 {
            None
        } else {
            Some(Instant::now() + Duration::from_millis(timeout_ms))
        };

        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let stdout = out_reader.join().unwrap_or_default();
                    let stderr = err_reader.join().unwrap_or_default();
                    return Ok(ProcessOutcome::new(
                        stdout,
                        stderr,
                        exit_code(&status),
                    ));
                }
                Ok(None) => {
                    if let Some(limit) = deadline {
                        if Instant::now() >= limit {
                            kill_tree(&mut child);
                            let _ = child.wait();
                            let _ = out_reader.join();
                            let _ = err_reader.join();
                            return Err(AppError::process(-1, "timeout"));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(self.poll_interval_ms));
                }
                Err(err) => return Err(AppError::from(err)),
            }
        }
    }
}

/// 读空一个管道（进程退出/被杀后管道关闭，线程自然结束）。
fn read_all<R: Read>(pipe: Option<R>) -> String {
    let mut buf = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut buf);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// 超时清理：Windows 用 taskkill 杀整棵子进程树；其它平台退回只杀父进程。
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let mut cmd = std::process::Command::new("taskkill");
        cmd.args(["/PID", pid.as_str(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000);
        let _ = cmd.status();
    }
    #[cfg(not(windows))]
    {
        let _ = child.kill();
    }
}

/// 一次调用的记录，供断言「参数里只有 cookie 路径、没有 cookie 值」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub program: String,
    pub args: Vec<String>,
    pub timeout_ms: u64,
}

/// 测试替身：按序返回预设结果并记录每次调用；供各适配器做只读验证与失败注入。
pub struct FakeRunner {
    results: RefCell<VecDeque<Result<ProcessOutcome, AppError>>>,
    pub calls: RefCell<Vec<Call>>,
}

impl FakeRunner {
    pub fn new(results: Vec<Result<ProcessOutcome, AppError>>) -> Self {
        Self {
            results: RefCell::new(results.into_iter().collect()),
            calls: RefCell::new(Vec::new()),
        }
    }

    /// 单个成功结果，stdout 为给定文本。
    pub fn from_stdout(stdout: &str) -> Self {
        Self::new(vec![Ok(ProcessOutcome::new(
            stdout.to_owned(),
            String::new(),
            0,
        ))])
    }

    pub fn call_count(&self) -> usize {
        self.calls.borrow().len()
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        timeout_ms: u64,
    ) -> Result<ProcessOutcome, AppError> {
        self.calls.borrow_mut().push(Call {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            timeout_ms,
        });
        match self.results.borrow_mut().pop_front() {
            Some(result) => result,
            None => Ok(ProcessOutcome::new(String::new(), String::new(), 0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::error::ErrorCode;

    #[test]
    fn fake_runner_records_calls_and_returns_queued_result() {
        let runner = FakeRunner::from_stdout("ok");
        let out = runner.run("prog", &["a", "b"], 123).expect("fake ok");
        assert_eq!(out.stdout, "ok");
        assert_eq!(runner.call_count(), 1);
        let call = runner.calls.borrow()[0].clone();
        assert_eq!(call.program, "prog");
        assert_eq!(call.args, vec!["a", "b"]);
        assert_eq!(call.timeout_ms, 123);
    }

    #[test]
    fn fake_runner_injects_error_result() {
        let runner = FakeRunner::new(vec![Err(AppError::process(-1, "timeout"))]);
        let err = runner.run("prog", &[], 1).expect_err("fake err");
        assert_eq!(err.code(), ErrorCode::Process { exit: -1 });
    }

    #[test]
    fn fake_runner_exhausted_defaults_to_empty_success() {
        let runner = FakeRunner::new(vec![]);
        let out = runner.run("prog", &[], 0).expect("default ok");
        assert!(out.success());
        assert!(out.stdout.is_empty());
    }
}
