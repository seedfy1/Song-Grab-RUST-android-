//! 失败分类：只消费 L0 `ErrorCode` / `sidecar_label`，不解析原始 stderr。
//!
//! 语义与 `music-dl-sidecar/internal/contract/exit_codes.json`（及 `contract.go`
//! 的 `Code*` 常量）逐字对齐；跨语言一致性由 `tests/test_exit_code_contract.py`
//! 在 CI 重放校验。退出码只表进程状态，具体原因以信封 `error.code` 为准。

use crate::l0::error::{sidecar_label, AppError, ErrorCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Config,
    Io,
    Json,
    Process,
    /// sidecar code 3：通用业务或网络错误（`generic`）。
    Generic,
    /// sidecar code 2：参数/用法错误（`usage`）。
    Usage,
    /// sidecar code 4：音质不可用/不支持（`quality_unavailable`）。
    QualityUnavailable,
    /// sidecar code 5：需要登录、VIP 或版权限制（`restricted`）。
    Restricted,
    /// sidecar code 6：该音源未实现此能力（`unsupported`）。
    Unsupported,
    NotFound,
    Other,
}

/// 变体名与 L0 `ErrorCode` 逐字对齐；sidecar 子码按共享码表映射语义。
pub fn classify(code: ErrorCode) -> FailureKind {
    match code {
        ErrorCode::Config => FailureKind::Config,
        ErrorCode::Io => FailureKind::Io,
        ErrorCode::Json => FailureKind::Json,
        ErrorCode::Process { .. } => FailureKind::Process,
        ErrorCode::Sidecar { code: 2 } => FailureKind::Usage,
        ErrorCode::Sidecar { code: 3 } => FailureKind::Generic,
        ErrorCode::Sidecar { code: 4 } => FailureKind::QualityUnavailable,
        ErrorCode::Sidecar { code: 5 } => FailureKind::Restricted,
        ErrorCode::Sidecar { code: 6 } => FailureKind::Unsupported,
        ErrorCode::Sidecar { .. } => FailureKind::Other,
        ErrorCode::NotFound => FailureKind::NotFound,
        ErrorCode::Other => FailureKind::Other,
    }
}

/// 分类 + 稳定标签；输出只来自 L0 映射码，不带原始 stderr 文本。
pub fn describe(err: &AppError) -> (FailureKind, &'static str) {
    (classify(err.code()), err.code().label())
}

/// sidecar 的语义标签直接取 L0 共享码表，不重新解释 stderr。
pub fn sidecar_semantic(code: i32) -> &'static str {
    sidecar_label(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR：逐码断言分类结果与共享码表一致，不是只抽样。
    #[test]
    fn every_declared_sidecar_code_is_classified() {
        let expected = [
            (0, FailureKind::Other, "ok"),
            (2, FailureKind::Usage, "usage"),
            (3, FailureKind::Generic, "generic"),
            (4, FailureKind::QualityUnavailable, "quality_unavailable"),
            (5, FailureKind::Restricted, "restricted"),
            (6, FailureKind::Unsupported, "unsupported"),
        ];
        for (code, kind, semantic) in expected {
            assert_eq!(classify(ErrorCode::Sidecar { code }), kind);
            assert_eq!(sidecar_semantic(code), semantic);
        }
        assert_eq!(sidecar_semantic(99), "unknown");
    }

    #[test]
    fn describe_does_not_leak_raw_stderr() {
        let err = AppError::sidecar(3, "原始 stderr 文本不应出现");
        let (kind, label) = describe(&err);
        assert_eq!(kind, FailureKind::Generic);
        assert_eq!(label, "sidecar");
        assert_eq!(sidecar_semantic(3), "generic");
        assert!(!label.contains("stderr"));
        assert!(!sidecar_semantic(3).contains("stderr"));
    }

    #[test]
    fn non_sidecar_codes_keep_l0_names() {
        assert_eq!(classify(ErrorCode::Config), FailureKind::Config);
        assert_eq!(classify(ErrorCode::Io), FailureKind::Io);
        assert_eq!(classify(ErrorCode::Json), FailureKind::Json);
        assert_eq!(classify(ErrorCode::Process { exit: 1 }), FailureKind::Process);
        assert_eq!(classify(ErrorCode::NotFound), FailureKind::NotFound);
        assert_eq!(classify(ErrorCode::Other), FailureKind::Other);
    }
}
