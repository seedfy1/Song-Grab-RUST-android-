//! 文本判据：对齐 `songgrab_core.py` 的 title_matched（:682-793）、
//! parse_duration（:796-804）、parse_playlist_text（:5461-5479）。

use super::normalize::normalize;

fn is_title_split(ch: char) -> bool {
    ch.is_whitespace()
        || "【】[]（）()『』「」<>《》/／|｜~～-—_,，。:：;；+".contains(ch)
}

pub fn title_tokens(title: &str) -> Vec<&str> {
    title.split(|c: char| is_title_split(c)).filter(|t| !t.is_empty()).collect()
}

/// `《([^《》]*)》` 的捕获内容。
pub(crate) fn book_inners(title: &str) -> Vec<String> {
    let chars: Vec<char> = title.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '《' {
            let mut j = i + 1;
            let mut ok = false;
            while j < chars.len() {
                if chars[j] == '《' {
                    break;
                }
                if chars[j] == '》' {
                    ok = true;
                    break;
                }
                j += 1;
            }
            if ok {
                out.push(chars[i + 1..j].iter().collect());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

pub(crate) fn book_count(text: &str) -> usize {
    book_inners(text).len()
}

/// `_QUOTE_RX`：去掉成对引号与书名号包裹的内容（替换为空格）。
pub(crate) fn strip_quote_spans(title: &str) -> String {
    let chars: Vec<char> = title.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let close = match chars[i] {
            '"' => Some('"'),
            '“' => Some('”'),
            '「' => Some('」'),
            '『' => Some('』'),
            '《' => Some('》'),
            _ => None,
        };
        if let Some(close_ch) = close {
            let mut j = i + 1;
            let mut found = None;
            while j < chars.len() {
                if chars[j] == close_ch {
                    found = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(end) = found {
                out.push(' ');
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `_QUOTE_PAIRS` 的捕获内容：开 `“"「『`，内容 1..=300 且不含任何闭引号，闭 `”"」』`。
fn quote_inners(title: &str) -> Vec<String> {
    const OPENS: [char; 4] = ['“', '"', '「', '『'];
    const CLOSES: [char; 4] = ['”', '"', '」', '』'];
    let chars: Vec<char> = title.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if OPENS.contains(&chars[i]) {
            let mut j = i + 1;
            let mut close_at = None;
            while j < chars.len() && j - i <= 301 {
                if CLOSES.contains(&chars[j]) {
                    close_at = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(end) = close_at {
                let len = end - i - 1;
                if (1..=300).contains(&len) {
                    out.push(chars[i + 1..end].iter().collect());
                    i = end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// 去掉 `_TAG_RX` 的标签块（【】[]（）『』）并替换为空格。
pub(crate) fn strip_tag_blocks(title: &str) -> String {
    strip_blocks(title, false)
}

pub(crate) fn strip_bracket_blocks(title: &str) -> String {
    strip_blocks(title, true)
}

fn strip_blocks(title: &str, include_parens: bool) -> String {
    let chars: Vec<char> = title.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let close = match chars[i] {
            '【' => Some('】'),
            '[' => Some(']'),
            '（' => Some('）'),
            '『' => Some('』'),
            '(' if include_parens => Some(')'),
            '<' if include_parens => Some('>'),
            _ => None,
        };
        if let Some(close_ch) = close {
            let mut j = i + 1;
            let mut found = None;
            while j < chars.len() {
                if chars[j] == close_ch {
                    found = Some(j);
                    break;
                }
                if chars[j] == chars[i] && chars[j] != '"' {
                    // 不允许嵌套同名开标签穿过（正则 [^】] 会把内层开标签算内容）
                }
                j += 1;
            }
            if let Some(end) = found {
                out.push(' ');
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn lyric_like(title: &str) -> bool {
    let low = title.to_lowercase();
    const SIGNALS: [&str; 14] = [
        "无损", "官方", "完整版", "高音质", "hi-res", "hires", "mv", "cover", "翻唱",
        "ep", "ost", "bgm", "live", "原声",
    ];
    if SIGNALS.iter().any(|s| low.contains(s)) {
        return false;
    }
    let segs: Vec<&str> = title
        .split(['/', '|', '~', '～'])
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if segs.len() < 3 {
        return false;
    }
    segs.iter().all(|s| {
        let plain = !s
            .chars()
            .any(|c| c.is_ascii_alphanumeric() || "【】[]（）()<>《》".contains(c));
        let n = s.chars().count();
        plain && (2..=10).contains(&n)
    })
}

/// `any(w and w in nr for w in _TAIL_SORTED)`（供 `_emotion_title` 用）。
pub(crate) fn title_tail_word_in(nr: &str) -> bool {
    TAIL_WORDS.iter().any(|w| !w.is_empty() && nr.contains(w))
}

const TAIL_WORDS: [&str; 34] = [
    "在线听", "在线看", "在线播放", "完整版", "完整", "官方版", "修正版", "原版",
    "高清版", "高清", "超清", "无损版", "无损", "高音质", "附歌词", "带歌词",
    "含歌词", "中文字幕", "字幕版", "字幕", "试听版", "试听", "纯享版", "mv",
    "pv", "inst", "伴奏版", "4k", "8k", "1080p", "720p", "60帧", "60fps", "hires",
];

fn tail_only(extra: &str) -> bool {
    let mut rest = extra;
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        let mut best: Option<&str> = None;
        for w in TAIL_WORDS {
            if rest.starts_with(w) {
                let better = match best {
                    Some(b) => w.chars().count() > b.chars().count(),
                    None => true,
                };
                if better {
                    best = Some(w);
                }
            }
        }
        match best {
            Some(w) => rest = &rest[w.len()..],
            None => return false,
        }
    }
    true
}

fn ascii_alnum(ch: char) -> bool {
    ch.is_ascii() && ch.is_alphanumeric()
}

fn only_in_quotes(title: &str, key: &str) -> bool {
    let texts = quote_inners(title);
    if texts.is_empty() {
        return false;
    }
    if texts.iter().any(|t| normalize(t) == key) {
        return false;
    }
    if !texts.iter().any(|t| normalize(t).contains(key)) {
        return false;
    }
    let no_quotes = strip_quote_spans(title);
    let outside = strip_bracket_blocks(&no_quotes);
    let outside_key = normalize(&outside);
    if outside_key.contains(key) {
        return false;
    }
    outside_key.chars().count() >= 3
}

pub fn book_matched(title: &str, keyword: &str) -> bool {
    let k = normalize(keyword);
    if k.is_empty() {
        return false;
    }
    book_inners(title).iter().any(|inner| normalize(inner) == k)
}

fn plain_matched(title: &str, keyword: &str) -> bool {
    let k = normalize(keyword);
    if k.is_empty() {
        return false;
    }
    if only_in_quotes(title, &k) {
        return false;
    }
    if lyric_like(title) {
        return false;
    }
    let marks = book_inners(title);
    if !marks.is_empty() && !marks.iter().any(|m| normalize(m) == k) {
        return false;
    }
    if keyword.trim().chars().any(|c| c.is_whitespace()) {
        let tagged = strip_tag_blocks(title);
        let nt = normalize(&tagged);
        let nt_chars: Vec<char> = nt.chars().collect();
        let k_chars: Vec<char> = k.chars().collect();
        let klen = k_chars.len();
        if klen > 0 && nt_chars.len() >= klen {
            for at in 0..=(nt_chars.len() - klen) {
                if nt_chars[at..at + klen] == k_chars[..] {
                    let before = at.checked_sub(1).map(|x| nt_chars[x]);
                    let after = nt_chars.get(at + klen).copied();
                    if !before.is_some_and(ascii_alnum) && !after.is_some_and(ascii_alnum) {
                        return true;
                    }
                }
            }
        }
    }
    for tok in title_tokens(title) {
        let n = normalize(tok);
        if n.is_empty() {
            continue;
        }
        if n == k {
            return true;
        }
        if !n.contains(&k) {
            continue;
        }
        let extra = n.replacen(&k, "", 1);
        if !extra.is_empty()
            && !extra.chars().any(|c| c.is_alphanumeric())
            && n.chars().count().saturating_sub(k.chars().count()) <= 2
        {
            return true;
        }
        if tail_only(&extra) {
            return true;
        }
    }
    false
}

pub fn match_rank(title: &str, keyword: &str) -> u8 {
    let k = normalize(keyword);
    if k.is_empty() {
        return 0;
    }
    if book_matched(title, keyword) {
        return 2;
    }
    if plain_matched(title, keyword) {
        return 1;
    }
    0
}

/// 标题是否真的对得上歌名（挡住同名不同曲）。
pub fn title_matched(title: &str, keyword: &str) -> bool {
    match_rank(title, keyword) > 0
}

/// `'3:10'` / `'1:02:03'` → 秒。
pub fn parse_duration(text: &str) -> i64 {
    let mut total = 0i64;
    let mut any = false;
    for p in text.split(':') {
        let t = p.trim();
        if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(v) = t.parse::<i64>() {
                total = total * 60 + v;
                any = true;
            }
        }
    }
    if any {
        total
    } else {
        0
    }
}

/// 把歌单文本解析成歌名列表（对齐旧 `parse_playlist_text`）。
pub fn parse_playlist_text_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.split('\n') {
        let mut s = line.trim().to_string();
        if s.is_empty() || s.starts_with('#') || s.starts_with("//") || s.starts_with(';') {
            continue;
        }
        // ^[\-\*\u2022]\s*
        let first = s.chars().next();
        if matches!(first, Some('-') | Some('*') | Some('•')) {
            let mut rest = s.chars();
            rest.next();
            s = rest.as_str().trim_start().to_string();
        }
        // ^\d+\s*[.、)]\s*
        let chars: Vec<char> = s.chars().collect();
        let mut idx = 0;
        while idx < chars.len() && chars[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx > 0 {
            let mut k = idx;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if k < chars.len() && matches!(chars[k], '.' | '、' | ')') {
                let mut m = k + 1;
                while m < chars.len() && chars[m].is_whitespace() {
                    m += 1;
                }
                s = chars[m..].iter().collect();
            }
        }
        // [✅✔]\s*$ 后 strip
        let mut trimmed = s.trim().to_string();
        if let Some(last) = trimmed.chars().last() {
            if last == '✅' || last == '✔' {
                trimmed.pop();
                trimmed = trimmed.trim().to_string();
            }
        }
        if !trimmed.is_empty() {
            out.push(trimmed);
        }
    }
    out
}

/// 是否把 `word` 作为 ASCII/Unicode 单词整体出现（对齐 Python `\bword\b`）。
pub(crate) fn contains_word_ci(lower_haystack: &str, lower_word: &str) -> bool {
    if lower_word.is_empty() {
        return false;
    }
    let hay: Vec<char> = lower_haystack.chars().collect();
    let word: Vec<char> = lower_word.chars().collect();
    let wlen = word.len();
    if wlen > hay.len() {
        return false;
    }
    for at in 0..=(hay.len() - wlen) {
        if hay[at..at + wlen] != word[..] {
            continue;
        }
        let before = at.checked_sub(1).map(|i| hay[i]);
        let after = hay.get(at + wlen).copied();
        let before_word = before.is_some_and(is_word_char);
        let after_word = after.is_some_and(is_word_char);
        if !before_word && !after_word {
            return true;
        }
    }
    false
}

pub(crate) fn count_word_ci(lower_haystack: &str, lower_word: &str) -> usize {
    if lower_word.is_empty() {
        return 0;
    }
    let hay: Vec<char> = lower_haystack.chars().collect();
    let word: Vec<char> = lower_word.chars().collect();
    let wlen = word.len();
    if wlen == 0 || wlen > hay.len() {
        return 0;
    }
    let mut count = 0usize;
    let mut at = 0usize;
    while at + wlen <= hay.len() {
        if hay[at..at + wlen] == word[..] {
            let before = at.checked_sub(1).map(|i| hay[i]);
            let after = hay.get(at + wlen).copied();
            let before_word = before.is_some_and(is_word_char);
            let after_word = after.is_some_and(is_word_char);
            if !before_word && !after_word {
                count += 1;
                at += wlen;
                continue;
            }
        }
        at += 1;
    }
    count
}

pub(crate) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// 把「歌名+作者」按 + 从右往左切成若干种解释，最后一种是整行当歌名。
/// 对齐旧核心 `split_author_choices`：`A+B+C` → [("A+B","C"), ("A","B+C"), ("A+B+C","")]；
/// 空段跳过；端点单个 + 剥离（++ 不剥）。
pub fn split_author_choices(line: &str) -> Vec<(String, String)> {
    let s = line.trim();
    let parts: Vec<&str> = s.split('+').collect();
    let mut out: Vec<(String, String)> = Vec::new();
    if parts.len() > 1 {
        for i in (1..parts.len()).rev() {
            let left = &parts[..i];
            let right = &parts[i..];
            if left.iter().any(|p| p.trim().is_empty()) || right.iter().any(|p| p.trim().is_empty()) {
                continue;
            }
            let song = left.join("+").trim().to_owned();
            let artist = right.join("+").trim().to_owned();
            if !song.is_empty() && !artist.is_empty() {
                out.push((song, artist));
            }
        }
    }
    let mut clean = s.to_owned();
    if clean.ends_with('+') && !clean.ends_with("++") {
        clean.pop();
    }
    if clean.starts_with('+') && !clean.starts_with("++") {
        clean.remove(0);
    }
    let clean = clean.trim();
    let fallback = if clean.is_empty() { s.to_owned() } else { clean.to_owned() };
    out.push((fallback, String::new()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_matched_exact() {
        assert!(title_matched("【初音ミク】三日月Step【r-906】", "三日月Step"));
    }

    #[test]
    fn title_matched_other_song_babel() {
        assert!(!title_matched("【电音部】いただきバベル / 黒鉄たま", "バベル"));
    }

    #[test]
    fn title_matched_other_song_heiki() {
        assert!(!title_matched("平気なんですよ本当に / 初音ミク+Sohbana", "平気？"));
    }

    #[test]
    fn title_matched_multiword_en() {
        assert!(title_matched("大肥鱼单曲 - Let Me Go 动画PV 【AI MV大赛】", "Let Me Go"));
    }

    #[test]
    fn title_matched_traditional_norm() {
        assert!(title_matched("驟雨の狭間 (Rainshower) / Silentroom", "骤雨の狭间"));
    }

    #[test]
    fn title_matched_unrelated() {
        assert!(!title_matched("15天花20万元打造黄金面具", "黄金数"));
    }

    #[test]
    fn parse_duration_mm_ss() {
        assert_eq!(parse_duration("3:10"), 190);
    }

    #[test]
    fn parse_duration_hh_mm_ss() {
        assert_eq!(parse_duration("1:02:03"), 3723);
    }

    #[test]
    fn parse_playlist_text_lines() {
        let text = "# 注释行\n1. 三日月Step ✅\n2、 春日寂寞\n- 延误列车\n\nGet Lucky\n// 也是注释\n";
        assert_eq!(
            super::parse_playlist_text_lines(text),
            vec!["三日月Step", "春日寂寞", "延误列车", "Get Lucky"]
        );
    }

    #[test]
    fn split_author_choices_matches_old_core() {
        assert_eq!(
            super::split_author_choices("A+B+C"),
            vec![
                ("A+B".to_owned(), "C".to_owned()),
                ("A".to_owned(), "B+C".to_owned()),
                ("A+B+C".to_owned(), String::new())
            ]
        );
        assert_eq!(
            super::split_author_choices("A+B"),
            vec![
                ("A".to_owned(), "B".to_owned()),
                ("A+B".to_owned(), String::new())
            ]
        );
        assert_eq!(
            super::split_author_choices(" +A+ "),
            vec![("A".to_owned(), String::new())]
        );
        assert_eq!(super::split_author_choices("星河万里"), vec![("星河万里".to_owned(), String::new())]);
    }
}
