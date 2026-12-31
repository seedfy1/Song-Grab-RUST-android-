//! L0 子进程骨架：只定义签名与结果类型，不实际调用 `Command::new`（P3 L1 才接）。

use crate::l0::error::AppError;

/// 子进程执行签名骨架：P3 L1 适配器实现它，L0 只登记签名。
pub type ProcessRunner = fn(&str, &[&str]) -> Result<ProcessOutcome, AppError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutcome {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

impl ProcessOutcome {
    pub fn new(stdout: String, stderr: String, exit_code: i32) -> Self {
        Self {
            stdout,
            stderr,
            exit_code,
        }
    }

    pub fn success(&self) -> bool {
        self.exit_code == 0
    }

    /// 非零退出转为带 Exit Code 的领域错误；L3 以上不解析原始 stderr。
    pub fn into_error(self) -> Option<AppError> {
        if self.success() {
            None
        } else {
            Some(AppError::process(self.exit_code, "子进程非 0 退出"))
        }
    }
}

/// 把 `ExitStatus` 转为 i32；信号终止无 code 时记 -1。
pub fn exit_code(status: &std::process::ExitStatus) -> i32 {
    status.code().unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::error::ErrorCode;

    #[test]
    fn zero_exit_is_success() {
        let outcome = ProcessOutcome::new("out".to_owned(), String::new(), 0);
        assert!(outcome.success());
        assert!(outcome.into_error().is_none());
    }

    #[test]
    fn nonzero_exit_maps_to_error_with_code() {
        let outcome = ProcessOutcome::new(String::new(), "err".to_owned(), 2);
        assert!(!outcome.success());
        let err = outcome.into_error().unwrap();
        assert_eq!(err.code(), ErrorCode::Process { exit: 2 });
    }
}
