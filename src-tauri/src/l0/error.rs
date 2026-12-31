//! L0 领域错误类型：手写 `Display` + `Error` + `From` 实现「thiserror 风格」，不新增 crate。

use std::fmt;

/// 错误码：承载 L1 上游映射进来的各类来源码，L3 以上不解析原始 stderr。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    Config,
    Io,
    Json,
    Process { exit: i32 },
    Sidecar { code: i32 },
    NotFound,
    Other,
}

impl ErrorCode {
    /// 稳定字符串标签，供日志与外部协议使用。
    pub fn label(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Io => "io",
            Self::Json => "json",
            Self::Process { .. } => "process",
            Self::Sidecar { .. } => "sidecar",
            Self::NotFound => "not-found",
            Self::Other => "other",
        }
    }
}

/// sidecar 退出码语义表：与 `music-dl-sidecar/internal/contract/contract.go`
/// 的 `Exit*`/`Code*` 常量逐字一致（0/2/3/4/5/6），由
/// `music-dl-sidecar/internal/contract/exit_codes.json` 作机器可读单一事实源。
/// 依退出码 taxonomy ADR：每个可产生的码都声明为代码里的数据，且至少一个测试
/// 断言真实映射与声明一致；散文文档不作为唯一依据。
/// 退出码只表进程状态，具体语义以信封 `error.code` 为准，本表不二次解码 stderr。
pub const SIDECAR_SEMANTICS: &[(i32, &str)] = &[
    (0, "ok"),
    (2, "usage"),
    (3, "generic"),
    (4, "quality_unavailable"),
    (5, "restricted"),
    (6, "unsupported"),
];

pub fn sidecar_label(code: i32) -> &'static str {
    for (exit, semantic) in SIDECAR_SEMANTICS {
        if *exit == code {
            return semantic;
        }
    }
    "unknown"
}

/// 领域错误：错误码 + 已脱敏的消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    code: ErrorCode,
    message: String,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn sidecar(code: i32, message: impl Into<String>) -> Self {
        let msg = message.into();
        Self::new(
            ErrorCode::Sidecar { code },
            format!("{}: {msg}", sidecar_label(code)),
        )
    }

    pub fn process(exit: i32, message: impl Into<String>) -> Self {
        let msg = message.into();
        Self::new(ErrorCode::Process { exit }, format!("exit {exit}: {msg}"))
    }

    pub fn code(&self) -> ErrorCode {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code.label(), self.message)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        Self::new(ErrorCode::Io, err.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(ErrorCode::Json, err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 退出码 taxonomy ADR：逐码断言「真实映射 == 代码里声明的码表」，
    /// 且断言表本身完整（0/2/3/4/5/6），不是只抽样几个前缀。
    fn sidecar_codes_map_to_declared_semantics() {
        let expected = [
            (0, "ok"),
            (2, "usage"),
            (3, "generic"),
            (4, "quality_unavailable"),
            (5, "restricted"),
            (6, "unsupported"),
        ];
        assert_eq!(SIDECAR_SEMANTICS.len(), expected.len());
        for (i, (code, semantic)) in expected.iter().enumerate() {
            assert_eq!(SIDECAR_SEMANTICS[i].0, *code);
            assert_eq!(SIDECAR_SEMANTICS[i].1, *semantic);
            assert_eq!(sidecar_label(*code), *semantic);
        }
        assert_eq!(sidecar_label(99), "unknown");
        let mut seen = std::collections::HashSet::new();
        for (code, semantic) in SIDECAR_SEMANTICS {
            assert!(seen.insert(*code), "重复退出码: {code}");
            assert!(!semantic.is_empty());
        }
    }

    #[test]
    fn code_labels_are_stable() {
        assert_eq!(ErrorCode::Config.label(), "config");
        assert_eq!(ErrorCode::NotFound.label(), "not-found");
        assert_eq!(ErrorCode::Process { exit: 1 }.label(), "process");
    }

    #[test]
    fn display_uses_stable_code_label() {
        let err = AppError::new(ErrorCode::NotFound, "missing field");
        assert_eq!(err.to_string(), "[not-found] missing field");
    }

    #[test]
    fn process_error_carries_exit_code() {
        let err = AppError::process(7, "ffprobe");
        assert_eq!(err.code(), ErrorCode::Process { exit: 7 });
        assert!(err.message().contains("exit 7"));
    }

    #[test]
    fn sidecar_error_carries_code() {
        let err = AppError::sidecar(3, "timeout");
        assert_eq!(err.code(), ErrorCode::Sidecar { code: 3 });
        assert!(err.message().starts_with("generic: timeout"));
    }

    #[test]
    fn from_io_error() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "gone");
        let err: AppError = io.into();
        assert_eq!(err.code(), ErrorCode::Io);
    }

    #[test]
    fn from_json_error() {
        let json = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
        let err: AppError = json.into();
        assert_eq!(err.code(), ErrorCode::Json);
    }
}
