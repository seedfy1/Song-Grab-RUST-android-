//! B站搜索纯 Rust 实现：已接入 BiliAdapter / SourceResolver，替代 bili-fetch sidecar。
//!
//! 对齐旧 bili-fetch Go 版：搜索 `search/type`、只带 bilibili 域 Cookie、标题去标签并反转义、
//! 时长 `MM:SS` / `H:MM:SS` / 秒数 → 秒；结果映射为 L0 `SongDto`（stat.view→play、typename→tags）。
//! 不选歌、不下载、不写文件；网络传输经 `SearchTransport` 可注入假层，默认单测不联网。

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::bili_link::{mixin_key, parse_nav_wbi_keys, sign_wbi_query, NAV_API};
use crate::l0::dto::{SongDto, SourceDto};
use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;

pub const SEARCH_API: &str = "https://api.bilibili.com/x/web-interface/search/type";
pub const SEARCH_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/121.0.0.0 Safari/537.36 Edg/121.0.0.0";
pub const SEARCH_REFERER: &str = "https://www.bilibili.com/";
pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHttpResponse {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Timeout(String),
    Network(String),
}

/// 可注入传输层；默认真实实现走 ureq，测试用假实现不联网。
pub trait SearchTransport {
    fn get(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        timeout: Duration,
    ) -> Result<SearchHttpResponse, TransportError>;
}

pub struct UreqSearchTransport;

impl SearchTransport for UreqSearchTransport {
    fn get(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        timeout: Duration,
    ) -> Result<SearchHttpResponse, TransportError> {
        let agent = ureq::AgentBuilder::new().timeout(timeout).build();
        let mut req = agent.get(url);
        for (key, value) in headers {
            req = req.set(key, value.as_str());
        }
        match req.call() {
            Ok(resp) => {
                let status = resp.status();
                let body = resp
                    .into_string()
                    .map_err(|err| TransportError::Network(mask_log(&err.to_string())))?;
                Ok(SearchHttpResponse { status, body })
            }
            Err(ureq::Error::Status(code, _resp)) => Ok(SearchHttpResponse {
                status: code,
                body: String::new(),
            }),
            Err(ureq::Error::Transport(err)) => {
                let detail = mask_log(&err.to_string());
                if is_timeout_detail(&detail) {
                    Err(TransportError::Timeout(detail))
                } else {
                    Err(TransportError::Network(detail))
                }
            }
        }
    }
}

fn is_timeout_detail(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains("timed out") || lower.contains("timeout") || lower.contains("would block")
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::new();
    for byte in input.as_bytes() {
        let c = *byte;
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~') {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

/// 搜索 URL：page=1、page_size=20、search_type=video，参数顺序与 Go 版 url.Values.Encode 一致。
pub fn build_search_url(keyword: &str) -> String {
    format!(
        "{SEARCH_API}?keyword={}&page=1&page_size=20&search_type=video",
        percent_encode_component(keyword.trim())
    )
}

/// 只取 Netscape cookies.txt 中的 bilibili 域行拼 Cookie 头；不读/不混 netease_cookie.txt。
pub fn cookie_header_from_netscape(text: &str) -> String {
    super::bili_link::bili_cookie_header_from_text(text)
}

/// 读取指定 Cookie 文件并只取 bilibili 域；文件缺失或读取失败按无 Cookie 处理。
pub fn load_cookie_header(path: &Path) -> String {
    std::fs::read_to_string(path)
        .map(|text| cookie_header_from_netscape(&text))
        .unwrap_or_default()
}

/// 搜索请求头：UA / Referer / Accept；仅当 Cookie 非空时带 Cookie。
pub fn search_headers(cookie: &str) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("User-Agent", SEARCH_USER_AGENT.to_owned()),
        ("Referer", SEARCH_REFERER.to_owned()),
        ("Accept", "application/json".to_owned()),
    ];
    if !cookie.is_empty() {
        headers.push(("Cookie", cookie.to_owned()));
    }
    headers
}

fn parse_duration_value(value: &Value) -> f64 {
    match value {
        Value::Number(num) => num.as_f64().unwrap_or(0.0),
        Value::String(text) => parse_duration_str(text),
        _ => 0.0,
    }
}

/// 对齐旧 Go 版 parseDuration：空/非法返回 0；纯数字按秒；冒号格式逐段 ×60 相加。
pub fn parse_duration_str(raw: &str) -> f64 {
    let text = raw.trim();
    if text.is_empty() {
        return 0.0;
    }
    if let Ok(secs) = text.parse::<f64>() {
        return secs;
    }
    let mut total = 0.0f64;
    for part in text.split(':') {
        match part.trim().parse::<f64>() {
            Ok(value) => total = total * 60.0 + value,
            Err(_) => return 0.0,
        }
    }
    total
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    loop {
        let Some(lt) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        let after = &rest[lt + 1..];
        let Some(gt) = after.find('>') else {
            out.push_str(rest);
            break;
        };
        if gt == 0 {
            out.push_str(&rest[..=lt]);
            rest = &rest[lt + 1..];
        } else {
            out.push_str(&rest[..lt]);
            rest = &after[gt + 1..];
        }
    }
    out
}

fn decode_entity(entity: &str) -> Option<char> {
    let named = match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00A0}',
        "middot" => '·',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "laquo" => '«',
        "raquo" => '»',
        "ldquo" => '“',
        "rdquo" => '”',
        "lsquo" => '‘',
        "rsquo" => '’',
        _ => {
            let numeric = entity.strip_prefix('#')?;
            let code = if let Some(hex) = numeric.strip_prefix('x').or_else(|| numeric.strip_prefix('X')) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                numeric.parse::<u32>().ok()?
            };
            return char::from_u32(code);
        }
    };
    Some(named)
}

fn html_unescape(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        if let Some(end) = tail.find(';') {
            let entity = &tail[1..end];
            if let Some(decoded) = decode_entity(entity) {
                out.push(decoded);
                rest = &tail[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// 对齐旧 Go 版 cleanTitle：先去 HTML 标签，再反转义实体，最后 trim。
pub fn clean_title(raw: &str) -> String {
    html_unescape(&strip_html_tags(raw)).trim().to_owned()
}

/// 解析 B站搜索接口 JSON；API 非 0 或坏 JSON 返回明确 AppError，缺 bvid 的项跳过。
pub fn parse_search_json(text: &str) -> Result<Vec<SongDto>, AppError> {
    let value: Value = serde_json::from_str(text).map_err(|err| {
        AppError::new(ErrorCode::Json, format!("B站搜索返回非 JSON：{err}"))
    })?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        let message = value.get("message").and_then(Value::as_str).unwrap_or("");
        return Err(AppError::new(
            ErrorCode::Other,
            format!("B站搜索接口返回 code {code}：{message}"),
        ));
    }
    let Some(result) = value
        .get("data")
        .and_then(|data| data.get("result"))
        .and_then(Value::as_array)
    else {
        return Ok(Vec::new());
    };
    let mut songs = Vec::new();
    for item in result {
        let bvid = item.get("bvid").and_then(Value::as_str).unwrap_or("").trim();
        if bvid.is_empty() {
            continue;
        }
        let title = item.get("title").and_then(Value::as_str).unwrap_or("");
        let author = item.get("author").and_then(Value::as_str).unwrap_or("");
        let pic = item.get("pic").and_then(Value::as_str).unwrap_or("");
        let duration = item
            .get("duration")
            .map(parse_duration_value)
            .unwrap_or(0.0);
        let play = item.get("play").and_then(Value::as_i64).unwrap_or(0);
        let videos = item.get("videos").and_then(Value::as_u64).unwrap_or(0) as u32;
        let typename = item
            .get("typename")
            .and_then(Value::as_str)
            .unwrap_or("");
        let link = format!("https://www.bilibili.com/video/{bvid}");
        songs.push(SongDto {
            id: bvid.to_owned(),
            name: clean_title(title),
            artist: author.to_owned(),
            album: String::new(),
            duration,
            size: 0,
            bitrate: 0,
            cover: pic.to_owned(),
            link: link.clone(),
            extra: serde_json::Map::new(),
            source: Some(SourceDto {
                platform: "bilibili".to_owned(),
                canonical_url: link,
                source_id: bvid.to_owned(),
                fetched_at: String::new(),
            }),
            play,
            videos,
            tags: typename.to_owned(),
            from_music: false,
        });
    }
    Ok(songs)
}

fn map_transport_error(err: TransportError) -> AppError {
    match err {
        TransportError::Timeout(detail) => {
            AppError::new(ErrorCode::Other, format!("B站搜索超时：{}", mask_log(&detail)))
        }
        TransportError::Network(detail) => AppError::new(
            ErrorCode::Other,
            format!("B站搜索请求失败：{}", mask_log(&detail)),
        ),
    }
}

/// 复用 bili_link 的 nav / mixin key / WBI 签名，给 search/type 生成带 wts 与 w_rid 的 URL。
pub fn build_signed_search_url(keyword: &str, nav_text: &str, wts: u64) -> Result<String, AppError> {
    let (img_key, sub_key) = parse_nav_wbi_keys(nav_text)?;
    let mixin = mixin_key(&img_key, &sub_key);
    let params = [
        ("keyword", keyword.trim().to_owned()),
        ("page", "1".to_owned()),
        ("page_size", "20".to_owned()),
        ("search_type", "video".to_owned()),
    ];
    Ok(format!(
        "{SEARCH_API}?{}",
        sign_wbi_query(&params, &mixin, wts)
    ))
}

fn current_wts() -> Result<u64, AppError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|e| AppError::new(ErrorCode::Other, format!("系统时间异常：{e}")))
}

/// 取 nav 重算 WBI 签名；任一环节失败按无签名处理，不伪造成功。
fn signed_search_url_with_nav<T: SearchTransport>(
    keyword: &str,
    headers: &[(&'static str, String)],
    transport: &T,
    timeout: Duration,
    wts_offset: u64,
) -> Option<String> {
    let nav = transport.get(NAV_API, headers, timeout).ok()?;
    if nav.status != 200 {
        return None;
    }
    let wts = current_wts().ok()?.saturating_add(wts_offset);
    build_signed_search_url(keyword, &nav.body, wts).ok()
}

fn is_412(response: &SearchHttpResponse) -> bool {
    if response.status == 412 {
        return true;
    }
    serde_json::from_str::<Value>(&response.body)
        .ok()
        .and_then(|v| v.get("code").and_then(Value::as_i64))
        == Some(-412)
}

/// 走可注入传输层的搜索入口；测试用假传输层，不联网。
pub fn search_with_transport<T: SearchTransport>(
    keyword: &str,
    cookie_text: &str,
    transport: &T,
    timeout: Duration,
) -> Result<Vec<SongDto>, AppError> {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(ErrorCode::Other, "B站搜索关键词为空"));
    }
    let cookie = cookie_header_from_netscape(cookie_text);
    let headers = search_headers(&cookie);
    let signed = signed_search_url_with_nav(trimmed, &headers, transport, timeout, 0);
    let url = signed.clone().unwrap_or_else(|| build_search_url(trimmed));
    let response = transport
        .get(&url, &headers, timeout)
        .map_err(map_transport_error)?;
    if is_412(&response) {
        let Some(retry_url) = signed_search_url_with_nav(trimmed, &headers, transport, timeout, 1)
        else {
            return Err(AppError::new(
                ErrorCode::Other,
                "B站搜索 HTTP 412 风控拦截：请稍后再试或导入有效 Cookie，未重试以避免触发风控",
            ));
        };
        let retry = transport
            .get(&retry_url, &headers, timeout)
            .map_err(map_transport_error)?;
        if is_412(&retry) {
            return Err(AppError::new(
                ErrorCode::Other,
                "B站搜索 HTTP 412 风控拦截：已重算 WBI 签名重试一次仍失败，请稍后再试或导入有效 Cookie",
            ));
        }
        if retry.status != 200 {
            return Err(AppError::new(
                ErrorCode::Other,
                format!("B站搜索 HTTP {}", retry.status),
            ));
        }
        return parse_search_json(&retry.body);
    }
    if response.status != 200 {
        return Err(AppError::new(
            ErrorCode::Other,
            format!("B站搜索 HTTP {}", response.status),
        ));
    }
    parse_search_json(&response.body)
}

/// 联网入口：显式 Cookie 文件路径；None 时不带 Cookie。
/// 传原始 Netscape 文本给 search_with_transport，由其统一只取 bilibili 域。
pub fn search_bili(keyword: &str, cookie_file: Option<&Path>) -> Result<Vec<SongDto>, AppError> {
    let cookie_text = cookie_file
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    search_with_transport(keyword, &cookie_text, &UreqSearchTransport, SEARCH_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct FakeTransport {
        status: u16,
        body: String,
        error: Option<TransportError>,
        last_url: RefCell<String>,
        last_headers: RefCell<Vec<(String, String)>>,
    }

    impl SearchTransport for FakeTransport {
        fn get(
            &self,
            url: &str,
            headers: &[(&'static str, String)],
            _timeout: Duration,
        ) -> Result<SearchHttpResponse, TransportError> {
            *self.last_url.borrow_mut() = url.to_owned();
            *self.last_headers.borrow_mut() = headers
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect();
            if let Some(err) = self.error.clone() {
                return Err(err);
            }
            Ok(SearchHttpResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    fn ok_transport(body: &str) -> FakeTransport {
        FakeTransport {
            status: 200,
            body: body.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn search_json_maps_stats_typename_and_song_fields() {
        let body = r#"{"code":0,"data":{"result":[
            {"bvid":"BV1xx411c7mD","title":"<em class=\"keyword\">晴天</em> &amp; 周杰伦 &#39;Test&#39;","author":"某UP","pic":"//i0.hdslb.com/a.jpg","duration":"4:05","play":123456,"typename":"音乐综合","videos":2},
            {"bvid":"  ","title":"skip"},
            {"title":"no bvid"}
        ]}}"#;
        let songs = parse_search_json(body).expect("parse");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];
        assert_eq!(song.id, "BV1xx411c7mD");
        assert_eq!(song.name, "晴天 & 周杰伦 'Test'");
        assert_eq!(song.artist, "某UP");
        assert_eq!(song.album, "");
        assert_eq!(song.duration, 245.0);
        assert_eq!(song.cover, "//i0.hdslb.com/a.jpg");
        assert_eq!(song.link, "https://www.bilibili.com/video/BV1xx411c7mD");
        assert_eq!(song.play, 123456);
        assert_eq!(song.videos, 2);
        assert_eq!(song.tags, "音乐综合");
        assert!(!song.from_music);
        assert_eq!(song.size, 0);
        assert_eq!(song.bitrate, 0);
        let source = song.source.as_ref().expect("source");
        assert_eq!(source.platform, "bilibili");
        assert_eq!(source.source_id, "BV1xx411c7mD");
        assert_eq!(source.canonical_url, song.link);
    }

    #[test]
    fn duration_accepts_colon_numeric_and_invalid_values() {
        assert_eq!(parse_duration_str("3:35"), 215.0);
        assert_eq!(parse_duration_str("1:02:03"), 3723.0);
        assert_eq!(parse_duration_str("215"), 215.0);
        assert_eq!(parse_duration_str(""), 0.0);
        assert_eq!(parse_duration_str("3:"), 0.0);
        assert_eq!(parse_duration_str("abc"), 0.0);
        let numeric = r#"{"code":0,"data":{"result":[{"bvid":"BV1num","title":"x","duration":90},{"bvid":"BV1nd","title":"y","duration":1.5}]}}"#;
        let songs = parse_search_json(numeric).expect("parse numeric duration");
        assert_eq!(songs[0].duration, 90.0);
        assert_eq!(songs[1].duration, 1.5);
    }

    #[test]
    fn html_cleaning_strips_tags_before_unescaping() {
        assert_eq!(
            clean_title("  <em class=\"keyword\">A</em> &amp; B &lt;x&gt; &#x4E2D; &#39;ok&#39;  "),
            "A & B <x> 中 'ok'"
        );
        assert_eq!(clean_title("a < b"), "a < b", "无闭合尖括号不吞正文");
        assert_eq!(clean_title("x &unknown; y"), "x &unknown; y");
        assert_eq!(html_unescape("&nbsp;"), "\u{00A0}");
    }

    #[test]
    fn cookie_filter_keeps_only_bilibili_domain() {
        let netscape = "# Netscape HTTP Cookie File\n.bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tsecret\n#HttpOnly_.bilibili.com\tTRUE\t/\tFALSE\t0\tbili_jct\txyz\n.music.163.com\tTRUE\t/\tFALSE\t0\tMUSIC_U\tnetease-secret\n";
        let cookie = cookie_header_from_netscape(netscape);
        assert_eq!(cookie, "SESSDATA=secret; bili_jct=xyz");
        assert!(!cookie.contains("MUSIC_U") && !cookie.contains("netease-secret"));
        let headers = search_headers(&cookie);
        let map: std::collections::BTreeMap<_, _> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        assert_eq!(map.get("User-Agent").copied(), Some(SEARCH_USER_AGENT));
        assert_eq!(map.get("Referer").copied(), Some(SEARCH_REFERER));
        assert_eq!(map.get("Cookie").copied(), Some(cookie.as_str()));
        let no_cookie = search_headers("");
        assert!(!no_cookie.iter().any(|(k, _)| *k == "Cookie"));
    }

    #[test]
    fn http_412_500_and_timeout_map_to_masked_errors() {
        for status in [412u16, 500u16] {
            let fake = FakeTransport {
                status,
                body: String::new(),
                ..Default::default()
            };
            let err = search_with_transport("晴天", "", &fake, Duration::from_secs(1)).expect_err("status");
            assert_eq!(err.code(), ErrorCode::Other);
            assert!(err.message().contains(&format!("HTTP {status}")), "message={}", err.message());
        }
        let fake = FakeTransport {
            error: Some(TransportError::Timeout("operation timed out; cookie=secretvalue".to_owned())),
            ..Default::default()
        };
        let err = search_with_transport("晴天", "", &fake, Duration::from_secs(1)).expect_err("timeout");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(err.message().starts_with("B站搜索超时："));
        assert!(err.message().contains("cookie=***"));
        assert!(!err.message().contains("secretvalue"));
    }

    #[test]
    fn api_nonzero_and_bad_json_map_to_errors() {
        let api_err = parse_search_json(r#"{"code":-412,"message":"请求被拦截"}"#).expect_err("api code");
        assert_eq!(api_err.code(), ErrorCode::Other);
        assert!(api_err.message().contains("code -412"));
        assert!(api_err.message().contains("请求被拦截"));
        let bad = parse_search_json("not json").expect_err("bad json");
        assert_eq!(bad.code(), ErrorCode::Json);
        assert!(parse_search_json(r#"{"code":0,"data":{}}"#).expect("empty").is_empty());
    }

    #[test]
    fn search_with_fake_transport_builds_request_and_returns_candidates() {
        let body = r#"{"code":0,"data":{"result":[{"bvid":"BV1k1Gcz9ETR","title":"<em>晴天</em> - 周杰伦","author":"如歌如梦","pic":"//i1.hdslb.com/a.jpg","duration":"4:29","play":1412971,"typename":"音乐综合","videos":1}]}}"#;
        let fake = ok_transport(body);
        let netscape = ".bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tbili-secret\n.music.163.com\tTRUE\t/\tFALSE\t0\tMUSIC_U\tnetease-secret\n";
        let songs = search_with_transport("晴天", netscape, &fake, Duration::from_secs(20)).expect("search");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].id, "BV1k1Gcz9ETR");
        assert_eq!(songs[0].name, "晴天 - 周杰伦");
        assert_eq!(songs[0].duration, 269.0);
        let url = fake.last_url.borrow().clone();
        assert!(url.starts_with("https://api.bilibili.com/x/web-interface/search/type?"));
        assert!(url.contains("keyword=%E6%99%B4%E5%A4%A9"));
        assert!(url.contains("page=1") && url.contains("page_size=20") && url.contains("search_type=video"));
        let headers = fake.last_headers.borrow().clone();
        let cookie = headers
            .iter()
            .find(|(k, _)| k == "Cookie")
            .map(|(_, v)| v.as_str())
            .expect("Cookie header");
        assert_eq!(cookie, "SESSDATA=bili-secret");
        assert!(!cookie.contains("netease-secret"));
        let referer = headers.iter().find(|(k, _)| k == "Referer").map(|(_, v)| v.as_str());
        assert_eq!(referer, Some(SEARCH_REFERER));
    }

    #[test]
    fn empty_keyword_is_rejected_without_transport_call() {
        let fake = ok_transport("{}");
        let err = search_with_transport("   ", "", &fake, Duration::from_secs(1)).expect_err("empty");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(fake.last_url.borrow().is_empty());
    }

    const NAV_WITH_WBI: &str = r#"{"code":0,"data":{"wbi_img":{"img_url":"https://x/7cd084941338484aae1ad9425b84077c.png","sub_url":"https://x/4932caff0ff746eab6f01bf08b70ac45.png"}}}"#;
    const OK_SEARCH: &str = r#"{"code":0,"data":{"result":[{"bvid":"BV1k1Gcz9ETR","title":"晴天","author":"周杰伦","pic":"//i0.hdslb.com/a.jpg","duration":"4:29","play":1,"typename":"音乐综合","videos":1}]}}"#;

    struct SequenceTransport {
        responses: RefCell<Vec<SearchHttpResponse>>,
        urls: RefCell<Vec<String>>,
        headers: RefCell<Vec<Vec<(String, String)>>>,
    }

    impl SequenceTransport {
        fn new(responses: Vec<SearchHttpResponse>) -> Self {
            Self {
                responses: RefCell::new(responses),
                urls: RefCell::new(Vec::new()),
                headers: RefCell::new(Vec::new()),
            }
        }
    }

    impl SearchTransport for SequenceTransport {
        fn get(
            &self,
            url: &str,
            headers: &[(&'static str, String)],
            _timeout: Duration,
        ) -> Result<SearchHttpResponse, TransportError> {
            self.urls.borrow_mut().push(url.to_owned());
            self.headers.borrow_mut().push(
                headers
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
            );
            Ok(self.responses.borrow_mut().remove(0))
        }
    }

    fn resp(status: u16, body: &str) -> SearchHttpResponse {
        SearchHttpResponse {
            status,
            body: body.to_owned(),
        }
    }

    #[test]
    fn signed_search_url_reuses_bili_link_wbi_mixin_key() {
        let url = build_signed_search_url("晴天", NAV_WITH_WBI, 1702204169).expect("signed");
        assert!(url.starts_with("https://api.bilibili.com/x/web-interface/search/type?"));
        assert!(url.contains("wts=1702204169"));
        assert!(url.contains("w_rid="));
        assert!(url.contains("keyword=%E6%99%B4%E5%A4%A9"));
    }

    #[test]
    fn search_412_recomputes_wbi_signature_at_most_once_then_stops() {
        let nav = resp(200, NAV_WITH_WBI);
        let blocked = resp(412, "");
        let all = SequenceTransport::new(vec![
            nav.clone(),
            blocked.clone(),
            nav.clone(),
            blocked.clone(),
        ]);
        let err = search_with_transport("晴天", "", &all, Duration::from_secs(1)).expect_err("412");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(err.message().contains("412"));
        assert!(err.message().contains("重试一次仍失败"));
        assert_eq!(all.urls.borrow().len(), 4, "nav + 首次 + 重算 nav + 重试一次，不无限重试");
        assert!(all.urls.borrow()[1].contains("w_rid="));
        assert!(all.urls.borrow()[3].contains("w_rid="));
    }

    #[test]
    fn search_412_recovers_after_one_signature_retry() {
        let all = SequenceTransport::new(vec![
            resp(200, NAV_WITH_WBI),
            resp(412, ""),
            resp(200, NAV_WITH_WBI),
            resp(200, OK_SEARCH),
        ]);
        let songs = search_with_transport("晴天", "", &all, Duration::from_secs(1)).expect("recover");
        assert_eq!(songs.len(), 1);
        assert_eq!(all.urls.borrow().len(), 4);
        assert!(all.headers.borrow().iter().all(|h| h.iter().any(|(k, _)| k == "Referer")));
    }
}
