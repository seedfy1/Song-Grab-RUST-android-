//! L0 凭证遮罩：所有输出经过这里；cookie/token/secret/password 的值一律 `***`。

const SENSITIVE_KEYS: [&str; 4] = ["cookie", "token", "secret", "password"];

/// 键名是否敏感（大小写不敏感，子串命中）。
pub fn mask_value(key: &str) -> bool {
    let lowered = key.to_ascii_lowercase();
    SENSITIVE_KEYS.iter().any(|needle| lowered.contains(needle))
}

/// 遮罩一段日志文本：只遮「敏感键 + `=`/`:` + 值」的赋值形式，其余原样保留。
pub fn mask_log(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    loop {
        let lowered = rest.to_ascii_lowercase();
        let mut found: Option<(usize, usize)> = None;
        for key in SENSITIVE_KEYS {
            if let Some(pos) = lowered.find(key) {
                let is_earlier = match found {
                    Some((best, _)) => pos < best,
                    None => true,
                };
                if is_earlier {
                    found = Some((pos, key.len()));
                }
            }
        }

        let Some((start, key_len)) = found else {
            out.push_str(rest);
            break;
        };

        out.push_str(&rest[..start + key_len]);
        let after = &rest[start + key_len..];
        let sep_len = after
            .bytes()
            .take_while(|byte| matches!(byte, b'=' | b':' | b' ' | b'"' | b'\''))
            .count();
        let sep = &after.as_bytes()[..sep_len];
        out.push_str(&after[..sep_len]);

        if !sep.contains(&b'=') && !sep.contains(&b':') {
            // 只是提到敏感词而非赋值（如 "no token"），原样放过，继续找后面真正的赋值。
            rest = &after[sep_len..];
            continue;
        }

        let value_bytes = after.as_bytes();
        let mut end = sep_len;
        while end < value_bytes.len() {
            let byte = value_bytes[end];
            if matches!(
                byte,
                b' ' | b'\t' | b'\n' | b'\r' | b',' | b';' | b'"' | b'\'' | b')' | b']' | b'}'
                | b'&' | b'?'
            ) {
                break;
            }
            end += 1;
        }
        if end > sep_len {
            out.push_str("***");
        }
        rest = &after[end..];
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_detection_is_case_insensitive() {
        assert!(mask_value("Cookie"));
        assert!(mask_value("access_token"));
        assert!(mask_value("clientSecret"));
        assert!(mask_value("PASSWORD"));
        assert!(!mask_value("username"));
    }

    #[test]
    fn masks_equals_form() {
        assert_eq!(mask_log("cookie=abc123"), "cookie=***");
        assert_eq!(mask_log("url?token=xyz&a=1"), "url?token=***&a=1");
    }

    #[test]
    fn masks_json_form() {
        assert_eq!(mask_log(r#"{"token":"abc"}"#), r#"{"token":"***"}"#);
        assert_eq!(mask_log(r#""secret": "xyz""#), r#""secret": "***""#);
    }

    #[test]
    fn keeps_non_sensitive_text() {
        assert_eq!(mask_log("name=abc123 duration=1.0"), "name=abc123 duration=1.0");
        assert_eq!(mask_log("no token available"), "no token available");
    }

    #[test]
    fn empty_input_is_empty() {
        assert_eq!(mask_log(""), "");
    }
}
