//! 命名模板渲染：对齐 `songgrab_core.py::sanitize_filename`（现场读 807–841 行）。
//! 非法字符换全角、控制字符丢弃、空白折叠、UTF-8 安全截断保 `+`、
//! Windows 保留设备名加前导下划线、`unnamed` 兜底。

pub const DEFAULT_MAX_BYTES: usize = 120;

/// UTF-8 安全截断：不切在字符中间。
fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn is_reserved(stem: &str) -> bool {
    if matches!(stem, "con" | "prn" | "aux" | "nul") {
        return true;
    }
    let b = stem.as_bytes();
    b.len() == 4
        && (stem.starts_with("com") || stem.starts_with("lpt"))
        && matches!(b[3], b'1'..=b'9')
}

fn trim_tail(s: &str) -> String {
    s.trim().trim_end_matches(['.', ' ']).to_owned()
}

/// 清洗单个名称片段。
pub fn sanitize(name: &str, max_bytes: usize) -> String {
    let mut mapped = String::new();
    for ch in name.chars() {
        if (ch as u32) < 32 {
            continue;
        }
        mapped.push(match ch {
            '\\' => '＼',
            '/' => '／',
            ':' => '：',
            '*' => '＊',
            '?' => '？',
            '"' => '＂',
            '<' => '＜',
            '>' => '＞',
            '|' => '｜',
            other => other,
        });
    }

    let mut folded = String::new();
    let mut prev_ws = false;
    for ch in mapped.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                folded.push(' ');
            }
            prev_ws = true;
        } else {
            folded.push(ch);
            prev_ws = false;
        }
    }

    let mut out = trim_tail(&folded);
    if out.len() > max_bytes {
        if let Some(pos) = out.find('+') {
            let (head, tail) = out.split_at(pos);
            let room = max_bytes.saturating_sub(tail.len()).max(16);
            let trimmed_head = truncate_utf8(head, room);
            out = format!("{trimmed_head}{tail}");
            if out.len() > max_bytes {
                out = trim_tail(&truncate_utf8(&out, max_bytes));
            }
        } else {
            out = trim_tail(&truncate_utf8(&out, max_bytes));
        }
    }

    let stem = out.split('.').next().unwrap_or("").trim().to_lowercase();
    if is_reserved(&stem) {
        out.insert(0, '_');
    }
    if out.is_empty() {
        "unnamed".to_owned()
    } else {
        out
    }
}

/// 渲染成品主名：有作者时用 `歌名+作者`，否则只用歌名；再走 `sanitize`。
/// 文件名渲染：只用歌名；作者只进标签、不拼进文件名（旧契约 test_name_only N1/N4）。
/// `_artist` 保留形参以便调用方传参，不参与文件名。
pub fn render(name: &str, _artist: Option<&str>) -> String {
    sanitize(name, DEFAULT_MAX_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn illegal_chars_become_fullwidth() {
        assert_eq!(sanitize(r#"a\b/c:d*e?f"g<h>i|j"#, 120), "a＼b／c：d＊e？f＂g＜h＞i｜j");
    }

    #[test]
    fn control_chars_dropped_and_whitespace_folded() {
        assert_eq!(sanitize("  a\u{1}\t b  ", 120), "a b");
    }

    #[test]
    fn tail_dots_and_spaces_trimmed() {
        assert_eq!(sanitize("song.   ", 120), "song");
    }

    #[test]
    fn utf8_truncate_stays_within_byte_cap() {
        let long_name = "歌".repeat(100);
        let out = render(&long_name, Some("ROM邢锐"));
        assert!(out.len() <= DEFAULT_MAX_BYTES, "截断后不超字节上限");
    }

    #[test]
    fn reserved_device_names_get_underscore() {
        assert_eq!(sanitize("CON", 120), "_CON");
        assert_eq!(sanitize("lpt9", 120), "_lpt9");
        assert_eq!(sanitize("com0", 120), "com0");
    }

    #[test]
    fn empty_falls_back_to_unnamed() {
        assert_eq!(sanitize("", 120), "unnamed");
        assert_eq!(render("", None), "unnamed");
    }

    #[test]
    fn render_uses_name_only() {
        assert_eq!(render("星河万里", Some("ROM邢锐")), "星河万里");
        assert_eq!(render("星河万里", None), "星河万里");
        assert_eq!(render("晴天", Some("周杰伦")), "晴天");
        assert_eq!(render("A+B", Some("某人")), "A+B");
    }
}
