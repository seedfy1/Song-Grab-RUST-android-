//! 回退决策：纯逻辑，接 L0 `AppError`，不解析原始 stderr、不碰进程。
//!
//! 依据《后端分层重写指导》§4 回退链原文：
//! - CLI 缺失 / 超时 / 非 0 退出 → 回退 yt-dlp neteasemusic 线（这里落为「用候选稿件链接」）；
//! - 风控 -460 / 空 URL → 记「信息不足，未执行 + 原始片段」，不重试、不换路径；
//! - 档位不可用由上游阶梯自动降档，Rust 侧不叠第二层。
//!
//! sidecar 子码语义以 `music-dl-sidecar/internal/contract/exit_codes.json` 为准
//! （2=usage / 3=generic / 4=quality_unavailable / 5=restricted / 6=unsupported），
//! 由 `tests/test_exit_code_contract.py` 在 CI 重放校验。
//! 逐分支复核结论：下列决策与 Go 真实语义**相符**，故不改控制流——
//! 3(generic，通用业务或网络错误) 走回退线、2(usage) 登记信息不足不重试、
//! 4/5/6 语义明确原样上抛。此前错位只存在于 L0 标签与本节注释，已分别校正；
//! 「4 音质不可用应降档」不成立：阶梯降档由 sidecar 上游在取链内部完成，Rust 侧不叠第二层。

use crate::l0::error::{AppError, ErrorCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackDecision {
    /// 取链失败：改用候选自带的链接继续下载（回退线）。
    UseCandidateLink,
    /// 信息不足：登记后停在这里，不重试、不换路径。
    RegisterInsufficient,
    /// 语义明确的上游错误：原样上抛，不吞。
    Propagate,
}

/// 空 URL 判定：trim 后为空即「信息不足」，不做第二路径尝试。
pub fn empty_url_is_insufficient(url: &str) -> bool {
    url.trim().is_empty()
}

/// 取链失败时的回退决策。
pub fn decide_link_fallback(err: &AppError) -> FallbackDecision {
    match err.code() {
        // CLI 缺失：L1 spawn 失败映射为 Io → 回退线。
        ErrorCode::Io => FallbackDecision::UseCandidateLink,
        // 风控码 -460（上游以 Process exit 透出）→ 信息不足，不重试。
        ErrorCode::Process { exit } if is_risk_control_exit(exit) => {
            FallbackDecision::RegisterInsufficient
        }
        // 超时（L1 约定 -1）与普通非 0 退出 → 回退线。
        ErrorCode::Process { .. } => FallbackDecision::UseCandidateLink,
        // generic（sidecar 3，通用业务或网络错误）→ 回退候选链接继续下载。
        ErrorCode::Sidecar { code: 3 } => FallbackDecision::UseCandidateLink,
        // usage（sidecar 2，参数/用法错误）→ 信息不足，不重试、不换路径。
        ErrorCode::Sidecar { code: 2 } => FallbackDecision::RegisterInsufficient,
        // quality_unavailable / restricted（4/5）：语义明确，原样上抛。
        ErrorCode::Sidecar { code: 4 } | ErrorCode::Sidecar { code: 5 } => {
            FallbackDecision::Propagate
        }
        // unsupported（6，音源未实现此能力）与其它未知码：同样原样上抛。
        ErrorCode::Sidecar { .. } => FallbackDecision::Propagate,
        // 找不到候选 → 信息不足登记。
        ErrorCode::NotFound => FallbackDecision::RegisterInsufficient,
        // 配置 / JSON / 其它：不猜回退，原样上抛。
        ErrorCode::Config | ErrorCode::Json | ErrorCode::Other => FallbackDecision::Propagate,
    }
}

/// 风控码 -460 的显式判定（上游以 Process exit 透出时走信息不足）。
pub fn is_risk_control_exit(exit: i32) -> bool {
    exit == -460
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_missing_io_falls_back() {
        let e = AppError::new(ErrorCode::Io, "spawn failed");
        assert_eq!(decide_link_fallback(&e), FallbackDecision::UseCandidateLink);
    }

    #[test]
    fn timeout_and_nonzero_fall_back() {
        for exit in [-1, 1, 7, 255] {
            let e = AppError::process(exit, "downloader");
            assert_eq!(decide_link_fallback(&e), FallbackDecision::UseCandidateLink);
        }
    }

    /// 逐码断言回退决策与共享码表声明一致（退出码 taxonomy ADR 的测试要求）。
    #[test]
    fn declared_sidecar_codes_match_fallback_decisions() {
        let cases = [
            (2, FallbackDecision::RegisterInsufficient),
            (3, FallbackDecision::UseCandidateLink),
            (4, FallbackDecision::Propagate),
            (5, FallbackDecision::Propagate),
            (6, FallbackDecision::Propagate),
            (99, FallbackDecision::Propagate),
        ];
        for (code, decision) in cases {
            let e = AppError::sidecar(code, "upstream");
            assert_eq!(decide_link_fallback(&e), decision, "sidecar code {code}");
        }
    }

    #[test]
    fn risk_control_exit_is_detected() {
        assert!(is_risk_control_exit(-460));
        assert!(!is_risk_control_exit(7));
    }

    #[test]
    fn risk_control_exit_registers_insufficient_not_fallback() {
        let e = AppError::process(-460, "risk control");
        assert_eq!(decide_link_fallback(&e), FallbackDecision::RegisterInsufficient);
    }

    #[test]
    fn config_json_other_propagate() {
        for code in [ErrorCode::Config, ErrorCode::Json, ErrorCode::Other] {
            let e = AppError::new(code, "x");
            assert_eq!(decide_link_fallback(&e), FallbackDecision::Propagate);
        }
    }

    #[test]
    fn empty_url_detected() {
        assert!(empty_url_is_insufficient(""));
        assert!(empty_url_is_insufficient("   "));
        assert!(!empty_url_is_insufficient("https://x/y"));
    }
}
