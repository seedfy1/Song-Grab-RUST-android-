//! L5 统一命令返回 DTO：前端拿到的每个命令结果都是同一形状。
//!
//! 状态只区分「已接收并校验」「信息不足、未执行」「执行失败（已接线但本次没做成）」三种；不伪造成功、
//! 不把 `serde_json::Value` 透传到 L4。

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandStatus {
    /// 命令已接收，参数校验完成。
    Ok,
    /// 需要外部能力（dialog / shell / 网络 / 凭证）或未接线，本阶段未执行。
    InfoInsufficient,
    /// 命令已接线并校验，但本次操作失败（未选文件、读取失败、无结果可导出等）。
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandOutcome {
    pub ok: bool,
    pub status: CommandStatus,
    pub command: &'static str,
    pub message: String,
}

impl CommandOutcome {
    pub fn ok(command: &'static str, message: impl Into<String>) -> Self {
        Self {
            ok: true,
            status: CommandStatus::Ok,
            command,
            message: message.into(),
        }
    }

    pub fn insufficient(command: &'static str, why: impl Into<String>) -> Self {
        Self {
            ok: false,
            status: CommandStatus::InfoInsufficient,
            command,
            message: why.into(),
        }
    }

    pub fn failed(command: &'static str, why: impl Into<String>) -> Self {
        Self {
            ok: false,
            status: CommandStatus::Failed,
            command,
            message: why.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_outcome_has_ok_flag_and_stable_status() {
        let out = CommandOutcome::ok("set_theme", "主题参数已校验");
        assert!(out.ok);
        assert_eq!(out.status, CommandStatus::Ok);
        assert_eq!(out.command, "set_theme");
        assert_eq!(out.message, "主题参数已校验");
    }

    #[test]
    fn insufficient_outcome_is_not_success() {
        let out = CommandOutcome::insufficient("choose_out_dir", "需要文件对话框，链外");
        assert!(!out.ok);
        assert_eq!(out.status, CommandStatus::InfoInsufficient);
    }

    #[test]
    // clippy::bool_assert_comparison 会误伤 `assert_eq!(Value, bool)`（clippy#7548）；
    // 用 as_bool() 既避开字面 bool 比较，又保留失败时的实际类型信息。
    fn serde_uses_kebab_case_status_and_keeps_ok_field() {
        let value = serde_json::to_value(CommandOutcome::ok("ping", "pong")).expect("serialize");
        assert_eq!(value["ok"].as_bool(), Some(true));
        assert_eq!(value["status"], "ok");
        assert_eq!(value["command"], "ping");
        assert_eq!(value["message"], "pong");
        let insufficient =
            serde_json::to_value(CommandOutcome::insufficient("trial", "待接线")).expect("serialize");
        assert_eq!(insufficient["status"], "info-insufficient");
        assert_eq!(insufficient["ok"].as_bool(), Some(false));
    }

    #[test]
    fn failed_outcome_is_not_success_and_serializes_as_failed() {
        let out = CommandOutcome::failed("choose_out_dir", "未选择保存目录");
        assert!(!out.ok);
        assert_eq!(out.status, CommandStatus::Failed);
        let value = serde_json::to_value(&out).expect("serialize");
        assert_eq!(value["status"], "failed");
        assert_eq!(value["ok"].as_bool(), Some(false));
    }
}
