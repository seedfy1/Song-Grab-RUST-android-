//! 对齐 Go `music-dl-sidecar/internal/contract/contract.go`。
//!
//! stdio 输出信封、退出码、`Sanitize` 字段遮罩与 `Classify` 关键词口径逐行移植；
//! 机器可读事实源仍是 `music-dl-sidecar/internal/contract/exit_codes.json`，
//! 由 `tests/test_exit_code_contract.py` 与 `tests/equivalence_static.py` 重放校验。

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: i32 = 1;
pub const CLI_VERSION: &str = "0.1.0";

// 退出码与旧 netease-cli (go exitCodeFor) 对齐，并扩展 unsupported。
pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_GENERIC: i32 = 3;
pub const EXIT_QUALITY: i32 = 4;
pub const EXIT_RESTRICTED: i32 = 5;
pub const EXIT_UNSUPPORTED: i32 = 6;

pub const CODE_GENERIC: &str = "generic";
pub const CODE_USAGE: &str = "usage";
pub const CODE_QUALITY: &str = "quality_unavailable";
pub const CODE_RESTRICTED: &str = "restricted";
pub const CODE_UNSUPPORTED: &str = "unsupported";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ErrorDetail {
    pub code: String,
    pub message: String,
    pub exit: i32,
}

impl ErrorDetail {
    pub fn new(code: &str, message: &str, exit: i32) -> Self {
        Self { code: code.to_owned(), message: sanitize(message), exit }
    }
}

/// 统一信封：`source,omitempty`；`data` 失败恒为 null；`error` 为 null 或对象。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Envelope {
    pub ok: bool,
    pub command: String,
    #[serde(skip_serializing_if = "str_is_empty", default)]
    pub source: String,
    pub data: Value,
    pub error: Option<ErrorDetail>,
}

fn str_is_empty(s: &str) -> bool { s.is_empty() }

/// `Write` 把唯一一行 JSON 写到 stdout；stderr 只用于诊断日志，不参与业务解析。
/// Go `json.Encoder` 默认 `SetEscapeHTML(true)` 且转义 U+2028/U+2029；serde_json 不转，
/// 这里补齐，保证信封逐字节与 Go 侧一致（这些字符只可能出现在 JSON 字符串值里）。
pub fn write(env: &Envelope) -> String {
    match serde_json::to_string(env) {
        Ok(line) => format!("{}\n", escape_html_json(&line)),
        // 绝不输出纯换行：退化成一段静态合法的错误信封，保持「stdout 严格一行 JSON」。
        Err(_) => {
            let fallback = Envelope {
                ok: false,
                command: env.command.clone(),
                source: env.source.clone(),
                data: Value::Null,
                error: Some(ErrorDetail::new(CODE_GENERIC, "envelope serialization failed", EXIT_GENERIC)),
            };
            // 静态字段均为 String/Null，serde_json 不会再次失败；仍不输出裸换行。
            match serde_json::to_string(&fallback) {
                Ok(line) => format!("{}\n", escape_html_json(&line)),
                Err(_) => "{\"ok\":false,\"data\":null,\"error\":{\"code\":\"generic\",\"exit\":3}}\n".to_owned(),
            }
        }
    }
}

fn escape_html_json(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for ch in line.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn ok(command: &str, source: &str, data: Value) -> Envelope {
    Envelope {
        ok: true,
        command: command.to_owned(),
        source: source.to_owned(),
        data,
        error: None,
    }
}

pub fn err(command: &str, source: &str, code: &str, message: &str, exit: i32) -> Envelope {
    Envelope {
        ok: false,
        command: command.to_owned(),
        source: source.to_owned(),
        data: Value::Null,
        error: Some(ErrorDetail::new(code, message, exit)),
    }
}

/// 按字段遮罩凭证值（cookie/token/secret/password），保留错误码、阶段与状态码。
/// 与 Rust `l0/mask.rs::mask_log` 同口径，避免整条错误文本被替换成 *** 而失去可诊断性。
/// 与 Go `Sanitize` 的差别只在实现语言：ASCII 逐字节小写保证索引与 Go `strings.ToLower`
/// 对 ASCII 关键词/中文文本的长度一致性，分隔符/终止符集合逐字一致。
pub fn sanitize(input: &str) -> String {
    const KEYS: [&str; 4] = ["cookie", "token", "secret", "password"];
    let mut out = String::with_capacity(input.len());
    let mut rest = input.as_bytes();
    loop {
        let lowered = ascii_lower_bytes(rest);
        let mut start: Option<(usize, usize)> = None;
        for key in KEYS {
            if let Some(pos) = find_bytes(&lowered, key.as_bytes()) {
                if start.map(|(p, _)| pos < p).unwrap_or(true) {
                    start = Some((pos, key.len()));
                }
            }
        }
        let Some((start, key_len)) = start else {
            out.push_str(&String::from_utf8_lossy(rest));
            break;
        };
        out.push_str(&String::from_utf8_lossy(&rest[..start + key_len]));
        let after = &rest[start + key_len..];
        let mut sep_len = 0usize;
        while sep_len < after.len() && b"=: \"'".contains(&after[sep_len]) {
            sep_len += 1;
        }
        let sep = &after[..sep_len];
        out.push_str(&String::from_utf8_lossy(sep));
        if !sep.contains(&b'=') && !sep.contains(&b':') {
            rest = &after[sep_len..];
            continue;
        }
        let mut end = sep_len;
        while end < after.len()
            && !b" \t\n\r,;\"')]}&?".contains(&after[end])
        {
            end += 1;
        }
        if end > sep_len {
            out.push_str("***");
        }
        rest = &after[end..];
    }
    out
}

fn ascii_lower_bytes(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(|b| b.to_ascii_lowercase()).collect()
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return if needle.is_empty() { Some(0) } else { None };
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// 业务非零码（即使 HTTP 200 出现也属明确失败）：
/// -412 IP 风控、-352 UA/WBI 不合法、-799 请求频繁、-460/460 版权或 VIP 限制。
const RESTRICTED_BUSINESS_CODES: [&str; 5] = ["-412", "-352", "-799", "-460", "460"];

fn has_restricted_business_code(lower: &str) -> bool {
    for code in RESTRICTED_BUSINESS_CODES {
        for prefix in ["code ", "code=", "code:", "\"code\":"] {
            if lower.contains(&format!("{prefix}{code}")) {
                return true;
            }
        }
    }
    false
}

/// 契约关键词（`quality`/`unavailable`/`vip`/`login`/`copyright`/业务码）全为 ASCII；
/// 按 ASCII 小写与同文件 `sanitize` 同口径。Go `Classify` 亦只匹配这些 ASCII 关键词：
/// quality + unavailable/unsupported → 4；业务非零码 / vip/login/copyright → 5；其余 3。
pub fn classify(message: &str) -> (&'static str, i32) {
    // 与同文件 `sanitize` / `ascii_lower_bytes` 保持同一 ASCII 口径：
    // 契约关键词全为 ASCII，Unicode 小写会引入不必要的口径分叉。
    let lower = String::from_utf8_lossy(&ascii_lower_bytes(message.as_bytes())).into_owned();
    if lower.contains("quality")
        && (lower.contains("unavailable") || lower.contains("unsupported"))
    {
        return (CODE_QUALITY, EXIT_QUALITY);
    }
    if has_restricted_business_code(&lower)
        || lower.contains("vip")
        || lower.contains("login")
        || lower.contains("copyright")
    {
        return (CODE_RESTRICTED, EXIT_RESTRICTED);
    }
    (CODE_GENERIC, EXIT_GENERIC)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn exit_constants_match_shared_table() {
        assert_eq!([EXIT_OK, EXIT_USAGE, EXIT_GENERIC, EXIT_QUALITY, EXIT_RESTRICTED, EXIT_UNSUPPORTED],
                   [0, 2, 3, 4, 5, 6]);
        assert_eq!([CODE_USAGE, CODE_GENERIC, CODE_QUALITY, CODE_RESTRICTED, CODE_UNSUPPORTED],
                   ["usage", "generic", "quality_unavailable", "restricted", "unsupported"]);
    }

    #[test]
    fn classify_matches_go_exit_code_for() {
        assert_eq!(classify("quality unavailable"), (CODE_QUALITY, 4));
        assert_eq!(classify("quality unsupported"), (CODE_QUALITY, 4));
        assert_eq!(classify("api error: 请求被拦截 (code -412)"), (CODE_RESTRICTED, 5));
        assert_eq!(classify("code=-460"), (CODE_RESTRICTED, 5));
        assert_eq!(classify("\"code\":-799"), (CODE_RESTRICTED, 5));
        assert_eq!(classify("need vip"), (CODE_RESTRICTED, 5));
        assert_eq!(classify("login required"), (CODE_RESTRICTED, 5));
        assert_eq!(classify("copyright"), (CODE_RESTRICTED, 5));
        assert_eq!(classify("network timeout"), (CODE_GENERIC, 3));
    }

    #[test]
    fn sanitize_masks_only_credential_values() {
        assert_eq!(sanitize("cookie=abc123 unavailable"), "cookie=*** unavailable");
        assert_eq!(sanitize("token: SECRETVALUE end"), "token: *** end");
        assert_eq!(sanitize("cookie file missing"), "cookie file missing");
        assert_eq!(sanitize("quality unavailable"), "quality unavailable");
    }

    #[test]
    fn envelope_is_one_line_json_with_null_data_on_error() {
        let ok_line = write(&ok("search", "netease", Value::Null));
        assert!(ok_line.ends_with('\n'));
        assert_eq!(ok_line.matches('\n').count(), 1);
        let e = err("resolve", "netease", CODE_QUALITY, "cookie=abc quality unavailable", 4);
        let value: Value = serde_json::from_str(write(&e).trim()).unwrap_or_default();
        assert_eq!(value["ok"], false);
        assert!(value["data"].is_null());
        assert_eq!(value["error"]["exit"], 4);
        assert!(!value["error"]["message"].as_str().unwrap_or_default().contains("abc"));
    }

    #[test]
    fn write_escapes_html_like_go_json_encoder() {
        let line = write(&ok("search", "", serde_json::json!({ "keyword": "A<B>&C" })));
        assert!(line.contains("A\\u003cB\\u003e\\u0026C"));
        assert!(!line.contains("A<B>"));
    }

    #[test]
    fn source_is_omitted_when_empty() {
        let line = write(&ok("help", "", Value::Null));
        assert!(!line.contains("\"source\""));
    }
}
