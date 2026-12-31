//! 对齐 Go `internal/linkrules/rules.go` + `internal/linkrules/detect.go`。
//!
//! 7 源歌单链接的识别/归一化层：每个音源声明一组 `_VALID_URL` 形态的模式，
//! 由 `detect` 统一分发（suitable）；只做 URL 层识别与 ID 抽取，不联网、不伪造内容。
//! Rust `regex` 与 Go RE2 同为左最匹配、线性时间，`(?:...)`/`\d`/字符类语义一致；
//! `captures()` 的最后一个捕获组对应 Go `FindStringSubmatch` 取 `m[len(m)-1]`。

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// `Kind` 是链接指向的资源类型。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Playlist,
    Song,
    Album,
    #[default]
    Unknown,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Playlist => "playlist",
            Self::Song => "song",
            Self::Album => "album",
            Self::Unknown => "unknown",
        }
    }
}

/// `Match` 是一次识别结果。Original 保留原始链接、Canonical 只用于展示与去重。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Match {
    #[serde(default)] pub source: String,
    #[serde(default)] pub label: String,
    #[serde(default)] pub kind: Kind,
    #[serde(default)] pub id: String,
    #[serde(default)] pub original: String,
    #[serde(default)] pub canonical: String,
    #[serde(rename = "matchedBy", default)] pub matched_by: String,
    #[serde(default, skip_serializing_if = "str::is_empty")] pub note: String,
}

/// `Rule` 对应 yt-dlp 里一个 extractor 的 `_VALID_URL` 集合 + IE_NAME。
pub struct Rule {
    pub source: &'static str,
    pub label: &'static str,
    pub host_hints: &'static [&'static str],
    pub patterns: Vec<Regex>,
    pub canonical: fn(&str) -> String,
    pub evidence: &'static str,
    pub note: &'static str,
}

impl Rule {
    pub fn pattern_strings(&self) -> Vec<String> {
        self.patterns.iter().map(|p| p.as_str().to_owned()).collect()
    }
}

fn rule(
    source: &'static str,
    label: &'static str,
    host_hints: &'static [&'static str],
    patterns: &[&str],
    canonical: fn(&str) -> String,
    evidence: &'static str,
    note: &'static str,
) -> Rule {
    Rule {
        source,
        label,
        host_hints,
        // clippy::unreachable 属 restriction lint（默认 allow）；此处仅作「恒真正则也不可能失败」
        // 的收敛兜底，不改变控制流。若未来全局 deny，请改为 construct_fallback_regex()。
        patterns: patterns.iter().map(|p| Regex::new(p).unwrap_or_else(|_| Regex::new("$^").unwrap_or_else(|_| unreachable!()))).collect(),
        canonical,
        evidence,
        note,
    }
}

/// `Rules` 是 7 个音源的唯一事实源，顺序固定（与 l0/source_catalog.rs 的 SOURCES 对齐）。
/// Evidence / Note 与 Go 源码逐字一致，供 `tests/equivalence_static.py` 交叉核对。
fn build_rules() -> Vec<Rule> {
    vec![
        rule("bilibili", "B站", &["bilibili.com", "b23.tv"], &[
            r"(BV[0-9A-Za-z]+)",
            r"medialist/(?:detail|play)/ml([1-9][0-9]*)",
            r"(?:^|/)(?:favlist|fav|list/ml|favfolder|favresource)([1-9][0-9]*)",
            r"[?&]fid=([1-9][0-9]*)",
        ], |id| {
            if id.starts_with("BV") {
                format!("https://www.bilibili.com/video/{id}")
            } else {
                format!("https://www.bilibili.com/medialist/detail/ml{id}")
            }
        },
        "music-lib/bilibili/playlist.go ParsePlaylist `(BV\\w+)`; go-music-dl/core/bilibili_favorites.go biliFolderPath / biliShareURL; core/service.go GetOriginalLink(bilibili)",
        "BV 形态走合集/分P；medialist/ml 形态为收藏夹，上游以 fav:<mediaID> 命名空间路由。b23.tv 短链需一次重定向展开，本层不联网。"),
        rule("netease", "网易云", &["163.com", "126.net"], &[
            r"(?:#?/?)playlist(?:\?|/)(?:[^\d]*)?(\d+)",
            r"[?&]id=(\d+)",
        ], |id| format!("https://music.163.com/#/playlist?id={id}"),
        "music-lib/netease/netease.go parseNeteaseLink/parseNeteaseLinkCandidate（segments 判 kind + query 的 id）; core/service.go GetOriginalLink(netease, playlist)",
        "SPA 链接把 /playlist?id= 放在 fragment 里；music-lib 用 candidates（原串 / path?query / fragment）逐个尝试，本层同口径。"),
        rule("qq", "QQ音乐", &["qq.com", "gtimg.cn", "qpic.cn"], &[
            r"(?:^|/)playlist/(\d+)(?:[/?#]|$)",
            r"[?&](?:id|disstid|dissid)=(\d+)",
        ], |id| format!("https://y.qq.com/n/ryqq/playlist/{id}"),
        "music-lib/qq/playlist.go extractQQPlaylistID（url.Parse + segments + normalizeQQPlaylistID）; core/service.go GetOriginalLink(qq, playlist)",
        "id 必须纯数字（normalizeQQPlaylistID 逐 rune 校验）；仅当 path 含 playlist 时才取 query 的 id/disstid/dissid。"),
        rule("kugou", "酷狗", &["kugou.com", "kugou.net", "kgimg.com"], &[
            r"special/single/(\d+)\.html",
            r"songlist/(gcid_[a-zA-Z0-9]+)",
        ], |id| {
            if id.starts_with("gcid_") {
                String::new()
            } else {
                format!("https://www.kugou.com/yy/special/single/{id}.html")
            }
        },
        "music-lib/kugou/playlist.go ParsePlaylist 两分支; core/service.go GetOriginalLink(kugou, playlist)",
        "酷狗普通歌单未登录受官方限制可能只出前 10 首；gcid_ 形态的 canonical 上游为空，如实留空。"),
        rule("kuwo", "酷我", &["kuwo.cn", "kuwo.com", "kwcdn.com"], &[
            r"playlist_detail/(\d+)",
        ], |id| format!("http://www.kuwo.cn/playlist_detail/{id}"),
        "music-lib/kuwo/playlist.go ParsePlaylist `playlist_detail/(\\d+)`; core/service.go GetOriginalLink(kuwo, playlist)",
        "仅数字 id 一种形态。"),
        rule("migu", "咪咕", &["migu.cn", "migumusic.com", "12530.com"], &[
            r"playlistId=(\d+)",
            r"musicListId=(\d+)",
            r"(?:playlist|songlist)/(\d+)",
        ], |id| format!("https://music.migu.cn/v5/#/playlist?playlistId={id}&playlistType=ordinary"),
        "music-lib/migu/playlist.go ParsePlaylist 三 patterns + 裸 id 兜底; core/service.go GetOriginalLink(migu, playlist)",
        "canonical 在 fragment 里带 playlistId；music-lib 允许不含 / 的裸 id 直接当歌单 ID。"),
        rule("joox", "JOOX", &["joox.com", "jooxcdn.com"], &[
            r"joox\.com/.*/playlist/([^/?#]+)",
            r"(?:playlistid|playlist_id|id)=([^&]+)",
        ], |id| format!("https://www.joox.com/hk/playlist/{id}"),
        "music-lib/joox/playlist.go ParsePlaylist 两 patterns + 裸 id 兜底(len>8 且无 /); core/service.go GetOriginalLink(joox, playlist)",
        "README 标注歌单支持 OpenJOOX 接口和网页数据兜底；canonical 用 hk 站点与上游模板一致。"),
    ]
}

static RULES: OnceLock<Vec<Rule>> = OnceLock::new();

pub fn rules() -> &'static Vec<Rule> {
    RULES.get_or_init(build_rules)
}

/// `BareIDSources` 是 music-lib 允许「不含 / 的裸 id 直接当歌单 ID」的源。
pub fn is_bare_id_source(source: &str) -> bool {
    matches!(source, "migu" | "joox")
}

/// `RuleFor` 按 source key 取规则。
pub fn rule_for(source: &str) -> Option<&'static Rule> {
    let key = source.trim().to_lowercase();
    rules().iter().find(|r| r.source == key)
}

/// `Sources` 返回固定顺序的 7 个音源键（与 l0/source_catalog.rs SOURCES 一致）。
pub fn sources() -> Vec<String> {
    rules().iter().map(|r| r.source.to_owned()).collect()
}

/// `shareURL`：从分享文案里抽出第一个 http(s) 链接；没有则把整个输入 trim 后当作链接/id。
pub fn extract_url(input: &str) -> String {
    let s = input.trim();
    if s.is_empty() {
        return String::new();
    }
    static SHARE: OnceLock<Regex> = OnceLock::new();
    let rx = SHARE.get_or_init(|| {
        Regex::new(r#"https?://(?:[a-zA-Z0-9-]+\.)*[a-zA-Z0-9-]+\.[a-zA-Z]{2,}[^\s，。】）"']*"#)
            .unwrap_or_else(|_| Regex::new("$^").unwrap_or_else(|_| unreachable!()))
    });
    match rx.find(s) {
        Some(m) => m.as_str().to_owned(),
        None => s.to_owned(),
    }
}

/// `HostMatches` 用「等于或子域」判断，避免路径/查询里的 "163.com" 被误判成域名。
pub fn host_matches(host: &str, hints: &[&str]) -> bool {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    for h in hints {
        let h = h.trim().to_lowercase();
        if host == h || host.ends_with(&format!(".{h}")) {
            return true;
        }
    }
    false
}

/// 极简 URL 拆分，等价 Go `net/url.Parse` 在 `Detect` 中用到的 Scheme/Host/Path/RawQuery/Fragment。
#[derive(Debug, Clone, Default)]
pub struct UrlParts {
    pub host: String,
    pub hostname: String,
    pub path: String,
    pub raw_query: String,
    pub fragment: String,
}

pub fn parse_url(link: &str) -> UrlParts {
    let mut parts = UrlParts::default();
    let scheme_pos = link.find("://")
        .filter(|pos| *pos > 0 && link[..*pos].chars().all(|c| c.is_ascii_alphabetic()));
    // Go url.Parse 对无 scheme 的相对引用 Host 为空：不能把 "123456" 当成域名。
    let has_authority = scheme_pos.is_some();
    let rest = match scheme_pos {
        Some(pos) => &link[pos + 3..],
        None => link,
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if has_authority {
        parts.host = rest[..authority_end].to_owned();
    }
    let host = parts.host.as_str();
    parts.hostname = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host).to_owned();
    let hostname = if let Some(stripped) = parts.hostname.strip_prefix('[') {
        stripped.split(']').next().unwrap_or(stripped).to_owned()
    } else {
        parts.hostname.split(':').next().unwrap_or(&parts.hostname).to_owned()
    };
    parts.hostname = hostname;
    let tail = if has_authority { &rest[authority_end..] } else { rest };
    let (before_fragment, fragment) = match tail.split_once('#') {
        Some((b, f)) => (b, f),
        None => (tail, ""),
    };
    parts.fragment = fragment.to_owned();
    let (path, query) = match before_fragment.split_once('?') {
        Some((p, q)) => (p, q),
        None => (before_fragment, ""),
    };
    parts.path = path.to_owned();
    parts.raw_query = query.to_owned();
    parts
}

/// `Candidates` 返回 music-lib 同口径的候选串：原链接、path?query、fragment。
pub fn candidates(link: &str) -> Vec<String> {
    let mut out = vec![link.to_owned()];
    let u = parse_url(link);
    if !u.path.is_empty() && u.path != "/" {
        let mut p = u.path.clone();
        if !u.raw_query.is_empty() {
            p.push('?');
            p.push_str(&u.raw_query);
        }
        out.push(p);
    }
    // Go `strings.TrimPrefix(u.Fragment, "!")`：只剥一个前导 '!'。
    let frag = u.fragment.strip_prefix('!').unwrap_or(&u.fragment);
    let f = frag.trim();
    if !f.is_empty() {
        out.push(f.to_owned());
    }
    out
}

/// `KindOf` 只做「这段链接文本指向哪类资源」的保守判定。
pub fn kind_of(text: &str) -> Kind {
    let low = text.to_lowercase();
    if low.contains("playlist") || low.contains("songlist") || low.contains("tracklist")
        || low.contains("special/single") || low.contains("playlist_detail")
        || low.contains("/dj/") || low.contains("medialist/detail/ml") || low.contains("favlist")
    {
        Kind::Playlist
    } else if low.contains("album") {
        Kind::Album
    } else if low.contains("song") || low.contains("/track/") || low.contains("play_detail")
        || low.contains("/video/")
    {
        Kind::Song
    } else {
        Kind::Unknown
    }
}

/// `Detect` 识别一条分享文案里的歌单链接；返回 reason 仅用于如实告知未识别原因。
pub fn detect(input: &str) -> (Match, String) {
    let link = extract_url(input);
    if link.is_empty() {
        return (Match::default(), "empty input".to_owned());
    }
    let u = parse_url(&link);
    let has_host = !u.host.is_empty();
    let host_hints: Vec<&Rule> = if has_host {
        rules().iter().filter(|r| host_matches(&u.hostname, r.host_hints)).collect()
    } else {
        Vec::new()
    };
    // 有域名但不在 7 源后缀白名单里：直接如实拒绝，不能回退到全部规则乱命中。
    if has_host && host_hints.is_empty() {
        return (Match { original: link, kind: Kind::Unknown, ..Match::default() },
                "域名不在 7 源白名单内".to_owned());
    }
    if !has_host {
        return bare_id(&link);
    }
    for r in host_hints {
        let cands = candidates(&link);
        for (pi, p) in r.patterns.iter().enumerate() {
            for cand in &cands {
                // 兜底型 query 模式（如 [?&]id=）必须确认这段文本指向歌单。
                if pi > 0 && kind_of(cand) != Kind::Playlist {
                    continue;
                }
                let Some(m) = p.captures(cand) else { continue };
                if m.len() < 2 {
                    continue;
                }
                // 与 music-lib 一致：多捕获组时取最后一个（可选前缀组不参与 ID）。
                let id = m.get(m.len() - 1).map(|v| v.as_str().trim().to_owned()).unwrap_or_default();
                if id.is_empty() {
                    continue;
                }
                return (Match {
                    source: r.source.to_owned(),
                    label: r.label.to_owned(),
                    kind: Kind::Playlist,
                    id: id.clone(),
                    original: link,
                    canonical: (r.canonical)(&id),
                    matched_by: p.as_str().to_owned(),
                    note: r.note.to_owned(),
                }, String::new());
            }
        }
    }
    let kind = kind_of(&link);
    if kind == Kind::Song || kind == Kind::Album {
        return (Match { original: link, kind, ..Match::default() },
                "链接指向单曲/专辑，不是歌单；本工具只解析歌单链接".to_owned());
    }
    (Match { original: link, kind: Kind::Unknown, ..Match::default() },
     "未匹配到 7 源任一歌单链接形态".to_owned())
}

/// `bareID` 处理「不含 / 的裸 id 直接当歌单 ID」兜底；裸 id 不猜源。
pub fn bare_id(link: &str) -> (Match, String) {
    if link.is_empty() || link.contains('/') {
        return (Match { original: link.to_owned(), kind: Kind::Unknown, ..Match::default() },
                "不是可识别的歌单链接或裸 id".to_owned());
    }
    (Match {
        original: link.to_owned(),
        kind: Kind::Playlist,
        id: link.to_owned(),
        matched_by: "bare-id-ambiguous".to_owned(),
        ..Match::default()
    }, "裸 id 无域名信息，请用 --source 在 migu / joox 中显式指定".to_owned())
}

/// `WithSource` 用显式 --source 给歧义裸 id 补归属（只接受 BareIDSources 中的源）。
pub fn with_source(m: Match, source: &str) -> (Match, String) {
    let Some(r) = rule_for(source) else {
        return (m, format!("unknown source: {source}"));
    };
    if !is_bare_id_source(r.source) {
        return (m, format!("源 {} 不接受裸 id；请贴完整歌单链接", r.source));
    }
    if r.source == "joox" && m.id.len() <= 8 {
        return (m, "joox 裸 id 需长于 8 字符".to_owned());
    }
    let mut out = m;
    out.source = r.source.to_owned();
    out.label = r.label.to_owned();
    out.canonical = (r.canonical)(&out.id);
    out.note = r.note.to_owned();
    out.matched_by = "bare-id+--source".to_owned();
    (out, String::new())
}

/// `DetectAll` 批量识别，失败项也保留在结果里。
pub fn detect_all(inputs: &[String]) -> Vec<Match> {
    inputs.iter().map(|input| detect(input).0).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rules_cover_seven_sources_in_catalog_order() {
        assert_eq!(sources(), vec!["bilibili", "netease", "qq", "kugou", "kuwo", "migu", "joox"]);
    }

    #[test]
    fn golden_links_match_go_rules_test_vectors() {
        let cases: Vec<(&str, &str, &str)> = vec![
            ("https://www.bilibili.com/video/BV1xx411c7mD", "bilibili", "BV1xx411c7mD"),
            ("https://music.163.com/#/playlist?id=123456", "netease", "123456"),
            ("https://y.qq.com/n/ryqq/playlist/7788", "qq", "7788"),
            ("https://www.kugou.com/yy/special/single/1234.html", "kugou", "1234"),
            ("http://www.kuwo.cn/playlist_detail/4321", "kuwo", "4321"),
            ("https://music.migu.cn/v5/#/playlist?playlistId=999", "migu", "999"),
            ("https://www.joox.com/hk/playlist/abcdefghi", "joox", "abcdefghi"),
        ];
        for (link, source, id) in cases {
            let (m, reason) = detect(link);
            assert_eq!(reason, "", "{link}: {reason}");
            assert_eq!(m.source, source, "{link}");
            assert_eq!(m.id, id, "{link}");
            assert_eq!(m.kind, Kind::Playlist);
        }
    }

    #[test]
    fn share_text_extracts_first_url() {
        assert_eq!(extract_url("分享：https://music.163.com/#/playlist?id=123 好歌"),
                   "https://music.163.com/#/playlist?id=123");
        assert_eq!(extract_url("  裸文本  "), "裸文本");
    }

    #[test]
    fn host_allowlist_and_kind_gate() {
        let (m, reason) = detect("https://example.com/playlist/1");
        assert_eq!(m.source, "");
        assert_eq!(reason, "域名不在 7 源白名单内");
        let (m, reason) = detect("https://music.163.com/#/song?id=123");
        assert_eq!(m.kind, Kind::Song);
        assert!(reason.contains("不是歌单"));
    }

    #[test]
    fn bare_id_never_guesses_source() {
        let (m, reason) = detect("123456");
        assert_eq!(m.matched_by, "bare-id-ambiguous");
        assert_eq!(m.source, "");
        assert!(reason.contains("显式指定"));
        let (m2, reason2) = with_source(m, "migu");
        assert_eq!(reason2, "");
        assert_eq!(m2.source, "migu");
        assert_eq!(m2.matched_by, "bare-id+--source");
    }

    #[test]
    fn candidates_include_fragment_spa() {
        let cands = candidates("https://music.163.com/#/playlist?id=1");
        assert!(cands.iter().any(|c| c == "/playlist?id=1"));
    }
}
