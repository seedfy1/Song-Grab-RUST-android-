//! L5 参数校验：纯函数，可单测；不写盘、不起进程、不联网。
//!
//! 校验只做「形状是否合法」，不放业务规则（业务规则在 L3）。

/// 主题只接受 light / dark / system 三个稳定值。
pub fn valid_theme(theme: &str) -> bool {
    matches!(theme.trim(), "light" | "dark" | "system")
}

/// 更新源必须是 http(s) 绝对地址；空串视为非法。
pub fn valid_update_url(url: &str) -> bool {
    let url = url.trim();
    url.starts_with("http://") || url.starts_with("https://")
}

/// 只允许打开 B站普通视频页；拒绝其他站点、脚本协议与附加查询参数。
pub fn valid_bili_preview_url(url: &str) -> bool {
    let Some(bvid_tail) = url.trim().strip_prefix("https://www.bilibili.com/video/BV") else {
        return false;
    };
    (10..=32).contains(&bvid_tail.len())
        && bvid_tail.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// 词条清洗：去首尾空白、丢空项、去重（保序）、限长。
/// 纯校验，不回写前端 DOM；返回清洗后的副本。
pub fn sanitize_words(words: &[String], max_items: usize, max_chars: usize) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for word in words {
        let clean = word.trim().chars().take(max_chars).collect::<String>();
        if clean.is_empty() || seen.iter().any(|x| x == &clean) {
            continue;
        }
        seen.push(clean);
        if seen.len() >= max_items {
            break;
        }
    }
    seen
}

/// 歌单清洗：去首尾空白、丢空项、限条数与单条长度。
/// 与前端 `split('\n').trim().filter(Boolean)` 语义对齐。
pub fn sanitize_songs(songs: &[String], max_items: usize, max_chars: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for song in songs {
        let clean = song.trim().chars().take(max_chars).collect::<String>();
        if clean.is_empty() {
            continue;
        }
        out.push(clean);
        if out.len() >= max_items {
            break;
        }
    }
    out
}

/// Cookie 文本规范化（对齐旧 `parse_cookie_text` + `save_cookie_text` 口径）：
/// 兼容 Netscape 七列、`#HttpOnly_` 前缀、`Set-Cookie:` 前缀和 `name=value` 形式；
/// Netscape 行只保留 bilibili 域。返回（条数, 是否含 SESSDATA, 规范化文本）。
pub fn normalize_cookie_text(text: &str) -> (usize, bool, String) {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let mut line = raw.trim().to_string();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#HttpOnly_") {
            line = rest.to_string();
        } else if line.starts_with('#') {
            continue;
        }
        if line.to_ascii_lowercase().starts_with("set-cookie:") {
            line = line.split_once(':').map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 7 {
            let domain = parts[0].to_ascii_lowercase();
            let name = parts[5].trim();
            let value = parts[6].trim();
            if !name.is_empty() && domain.contains("bilibili") {
                push_pair(&mut pairs, name, value);
            }
            continue;
        }
        let seg = line.split(';').next().unwrap_or("").trim();
        let Some((name, value)) = seg.split_once('=') else { continue };
        let (name, value) = (name.trim(), value.trim());
        if !name.is_empty() && !name.starts_with('#') {
            push_pair(&mut pairs, name, value);
        }
    }
    let mut out = String::from("# Netscape HTTP Cookie File\n# 由肥鱼音乐导入\n\n");
    for (name, value) in &pairs {
        out.push_str(&format!(".bilibili.com\tTRUE\t/\tFALSE\t0\t{name}\t{value}\n"));
    }
    let has_sessdata = pairs.iter().any(|(name, _)| name == "SESSDATA");
    (pairs.len(), has_sessdata, out)
}

fn push_pair(pairs: &mut Vec<(String, String)>, name: &str, value: &str) {
    if let Some(existing) = pairs.iter_mut().find(|(n, _)| n == name) {
        existing.1 = value.to_owned();
    } else {
        pairs.push((name.to_owned(), value.to_owned()));
    }
}

/// 网易云 Cookie 文本规范化：接受原始 `name=value; ...` 文本和 Netscape 七列
/// （只保留 163.com / netease.com 域），输出 `name=value; name=value` 单行文本。
/// 返回（条数, 是否含 MUSIC_U, 规范化文本）。
pub fn normalize_netease_cookie_text(text: &str) -> (usize, bool, String) {
    const ATTRS: [&str; 7] = ["path", "domain", "expires", "max-age", "samesite", "secure", "httponly"];
    let mut pairs: Vec<(String, String)> = Vec::new();
    for raw in text.lines() {
        let mut line = raw.trim().to_string();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#HttpOnly_") {
            line = rest.to_string();
        } else if line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("set-cookie:") || lower.starts_with("cookie:") {
            line = line.split_once(':').map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 7 {
            let domain = parts[0].to_ascii_lowercase();
            let name = parts[5].trim();
            let value = parts[6].trim();
            if !name.is_empty() && (domain.contains("163.com") || domain.contains("netease.com")) {
                push_pair(&mut pairs, name, value);
            }
            continue;
        }
        for seg in line.split(';') {
            let seg = seg.trim();
            let Some((name, value)) = seg.split_once('=') else { continue };
            let (name, value) = (name.trim(), value.trim());
            let key = name.to_ascii_lowercase();
            if name.is_empty() || name.starts_with('#') || ATTRS.contains(&key.as_str()) {
                continue;
            }
            push_pair(&mut pairs, name, value);
        }
    }
    let has_music_u = pairs.iter().any(|(name, _)| name.eq_ignore_ascii_case("MUSIC_U"));
    let out = pairs
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
    (pairs.len(), has_music_u, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn theme_accepts_three_stable_values() {
        for value in ["light", "dark", "system", " dark "] {
            assert!(valid_theme(value), "{value}");
        }
        for value in ["", "blue", "auto"] {
            assert!(!valid_theme(value), "{value}");
        }
    }

    #[test]
    fn update_url_requires_http_scheme() {
        assert!(valid_update_url("https://example.com/a.json"));
        assert!(valid_update_url(" http://x/y "));
        assert!(!valid_update_url(""));
        assert!(!valid_update_url("ftp://x"));
        assert!(!valid_update_url("example.com"));
    }

    #[test]
    fn bili_preview_accepts_only_plain_video_pages() {
        assert!(valid_bili_preview_url("https://www.bilibili.com/video/BV1GJ411x7h7"));
        assert!(valid_bili_preview_url(" https://www.bilibili.com/video/BV1xx411c7mD "));
        for bad in [
            "",
            "javascript:alert(1)",
            "http://www.bilibili.com/video/BV1GJ411x7h7",
            "https://evil.example/video/BV1GJ411x7h7",
            "https://www.bilibili.com/video/av170001",
            "https://www.bilibili.com/video/BV1GJ411x7h",
            "https://www.bilibili.com/video/BV1GJ411x7h7?x=1",
            "https://www.bilibili.com/video/BV1GJ411x7h7#play",
            "https://www.bilibili.com/video/BV1GJ411x7h7/../../other",
            "https://www.bilibili.com/video/BV1GJ411x7h7%2Fother",
            "https://user@www.bilibili.com/video/BV1GJ411x7h7",
            "https://www.bilibili.com@evil.example/video/BV1GJ411x7h7",
            "https://www.bilibili.com/video/BV1GJ411x7h7\nhttps://evil.example",
        ] {
            assert!(!valid_bili_preview_url(bad), "{bad:?}");
        }
    }

    #[test]
    fn sanitize_words_trims_dedups_and_limits() {
        let raw = strings(&[" 原唱 ", "原唱", "", "官方", "现场", "LIVE"]);
        let out = sanitize_words(&raw, 3, 40);
        assert_eq!(out, strings(&["原唱", "官方", "现场"]));
    }

    #[test]
    fn sanitize_words_truncates_long_item() {
        let raw = vec!["abcdefghi".to_owned()];
        let out = sanitize_words(&raw, 10, 4);
        assert_eq!(out, vec!["abcd".to_owned()]);
    }

    #[test]
    fn sanitize_songs_drops_blanks_and_limits() {
        let raw = strings(&[" 星河万里 ", "", "   ", "关山酒", "第三首"]);
        let out = sanitize_songs(&raw, 2, 120);
        assert_eq!(out, strings(&["星河万里", "关山酒"]));
    }

    #[test]
    fn sanitize_songs_empty_input_is_empty() {
        assert!(sanitize_songs(&[], 100, 120).is_empty());
    }

    #[test]
    fn normalize_cookie_text_parses_netscape_and_keeps_bilibili_only() {
        let text = "# Netscape HTTP Cookie File\n.bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tabc%2C1\n#HttpOnly_.bilibili.com\tTRUE\t/\tFALSE\t0\tbili_jct\txyz\n.example.com\tTRUE\t/\tFALSE\t0\tother\tno\n";
        let (count, has_sessdata, out) = normalize_cookie_text(text);
        assert_eq!(count, 2);
        assert!(has_sessdata);
        assert!(out.contains(".bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tabc%2C1"));
        assert!(out.contains("bili_jct\txyz"));
        assert!(!out.contains("other\tno"));
    }

    #[test]
    fn normalize_cookie_text_parses_pairs_and_empty_input() {
        let (count, has, out) = normalize_cookie_text("SESSDATA=abc; path=/; domain=.bilibili.com\nbuvid3=def");
        assert_eq!(count, 2);
        assert!(has);
        assert!(out.contains("buvid3\tdef"));
        let (count, has, out) = normalize_cookie_text("# only comments\n");
        assert_eq!(count, 0);
        assert!(!has);
        assert!(out.ends_with("\n\n"));
    }

    #[test]
    fn normalize_netease_cookie_accepts_raw_and_drops_attributes() {
        let (count, has, out) = normalize_netease_cookie_text(
            "MUSIC_U=abc%3D1; path=/; domain=.music.163.com\n__csrf=xyz; Max-Age=3600\n",
        );
        assert_eq!(count, 2);
        assert!(has);
        assert_eq!(out, "MUSIC_U=abc%3D1; __csrf=xyz");
    }

    #[test]
    fn normalize_netease_cookie_filters_netscape_domains_and_strips_header() {
        let text = "# Netscape HTTP Cookie File\n.music.163.com\tTRUE\t/\tFALSE\t0\tMUSIC_U\tv1\n.example.com\tTRUE\t/\tFALSE\t0\tother\tno\n";
        let (count, has, out) = normalize_netease_cookie_text(text);
        assert_eq!(count, 1);
        assert!(has);
        assert_eq!(out, "MUSIC_U=v1");
        let (count, has, out) = normalize_netease_cookie_text("Cookie: __csrf=xyz; os=pc\n");
        assert_eq!(count, 2);
        assert!(!has);
        assert_eq!(out, "__csrf=xyz; os=pc");
        assert_eq!(normalize_netease_cookie_text(""), (0, false, String::new()));
    }
}
