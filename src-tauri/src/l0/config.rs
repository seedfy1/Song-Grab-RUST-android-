//! L0 配置与状态读取：只做读取 + DTO 化；不发起网络、不放业务规则、不做档位判断。

use std::path::{Path, PathBuf};

use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_value;

pub type JsonObject = serde_json::Map<String, serde_json::Value>;

/// 从可执行文件位置推断应用根目录（纯逻辑，便于单测），对应 Py 侧 `_app_root()`。
pub fn app_root_from_exe(exe: &Path) -> PathBuf {
    exe.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// 现场入口：用当前可执行文件位置。
pub fn app_root() -> Result<PathBuf, AppError> {
    let exe = std::env::current_exe()?;
    Ok(app_root_from_exe(&exe))
}

/// 解析配置 JSON 文本（纯逻辑），根节点必须是对象。
pub fn parse_json_object(json: &str) -> Result<JsonObject, AppError> {
    match serde_json::from_str::<serde_json::Value>(json)? {
        serde_json::Value::Object(map) => Ok(map),
        _ => Err(AppError::new(ErrorCode::Config, "配置根节点必须是对象")),
    }
}

/// 读磁盘 JSON 对象：`settings.json` / `ui_state.json` 走同一语义。
pub fn read_json_object(path: &Path) -> Result<JsonObject, AppError> {
    let text = std::fs::read_to_string(path)?;
    parse_json_object(&text)
}

/// 读取纯文本文件（使用说明等）；只做读取，不放业务规则，错误走 L0 AppError。
pub fn read_text_file(path: &Path) -> Result<String, AppError> {
    Ok(std::fs::read_to_string(path)?)
}

/// 凭证字段统一遮罩后输出；L0 不打印原文。原对象不变。
pub fn redacted_object(map: &JsonObject) -> JsonObject {
    map.iter()
        .map(|(key, value)| {
            let redacted = if mask_value(key) {
                serde_json::Value::String("***".to_owned())
            } else {
                value.clone()
            };
            (key.clone(), redacted)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_root_from_exe_returns_parent() {
        let exe = Path::new("D:/app/bin/songgrab.exe");
        assert_eq!(app_root_from_exe(exe), PathBuf::from("D:/app/bin"));
    }

    #[test]
    fn app_root_from_bare_name_is_empty_parent() {
        assert_eq!(app_root_from_exe(Path::new("songgrab.exe")), PathBuf::from(""));
    }

    #[test]
    fn parse_json_object_rejects_non_object() {
        assert!(parse_json_object("[1,2]").is_err());
        assert!(parse_json_object("{").is_err());
    }

    #[test]
    fn parse_json_object_ok() {
        let map = parse_json_object(r#"{"a":1}"#).unwrap();
        assert_eq!(map["a"], 1);
    }

    #[test]
    fn redacted_object_masks_credentials_only() {
        let map = parse_json_object(r#"{"cookie":"abc","name":"ok"}"#).unwrap();
        let out = redacted_object(&map);
        assert_eq!(out["cookie"], "***");
        assert_eq!(out["name"], "ok");
        assert_eq!(map["cookie"], "abc", "原对象不被改动");
    }
}
