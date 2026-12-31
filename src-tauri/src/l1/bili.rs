//! BiliAdapter：B站搜歌走内置纯 Rust 引擎（bili_search），稿件 JSON → SongDto；
//! 来源归一走 L0 SourceDto，无音乐三件套的字段缺就缺、不伪造。

use std::path::PathBuf;

use crate::l0::dto::{SongDto, SourceDto};
use crate::l0::error::AppError;
use crate::l2::dto::SongQuery;
use crate::l2::traits::SourceResolver;

use super::bili_search::{self, SearchTransport};

#[derive(Default)]
pub struct BiliAdapter {
    /// 显式 cookie 路径；None 时回落程序目录下的 cookies.txt（存在才用）。
    pub cookie_file: Option<PathBuf>,
}

/// 稿件 JSON（B站 view 风格）→ SongDto；缺字段登记，不补造专辑名。
pub fn from_view_json(value: &serde_json::Value) -> Result<SongDto, AppError> {
    let bvid = value["bvid"].as_str().unwrap_or("");
    let title = value["title"].as_str().unwrap_or("");
    let owner = value["owner"]["name"].as_str().unwrap_or("");
    let duration = value["duration"].as_f64().unwrap_or(0.0);
    if bvid.is_empty() && title.is_empty() {
        return Err(AppError::new(
            crate::l0::error::ErrorCode::NotFound,
            "稿件 JSON 缺 bvid/title",
        ));
    }
    Ok(SongDto {
        id: bvid.to_owned(),
        name: title.to_owned(),
        artist: owner.to_owned(),
        album: String::new(),
        duration,
        size: 0,
        bitrate: 0,
        cover: value["pic"].as_str().unwrap_or("").to_owned(),
        link: format!("https://www.bilibili.com/video/{bvid}"),
        extra: serde_json::Map::new(),
        // 稿件 JSON 有 stat.view / videos；缺字段留 0，不伪造播放量。
        play: value["stat"]["view"].as_i64().unwrap_or(0),
        videos: value["videos"].as_u64().unwrap_or(0) as u32,
        tags: value["tname"].as_str().unwrap_or("").to_owned(),
        from_music: false,
        source: Some(SourceDto {
            platform: "bilibili".to_owned(),
            canonical_url: format!("https://www.bilibili.com/video/{bvid}"),
            source_id: bvid.to_owned(),
            fetched_at: String::new(),
        }),
    })
}

/// 解析「稿件 JSON 文本」文本，供 L4 直接消费。
pub fn ingest_view_json(text: &str) -> Result<SongDto, AppError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    from_view_json(&value)
}

impl BiliAdapter {
    pub fn resolve_with_transport<T: SearchTransport>(
        &self,
        query: &SongQuery,
        transport: &T,
    ) -> Result<Vec<SongDto>, AppError> {
        // 手写作者进入搜索词：只搜歌名会把同名不同曲的候选混在一起。
        let keyword = match query.artist.as_deref() {
            Some(artist) if !artist.trim().is_empty() => {
                format!("{} {}", query.name, artist.trim())
            }
            _ => query.name.clone(),
        };
        let fallback = super::tools::default_cookie_file();
        let cookie_text = self
            .cookie_file
            .as_deref()
            .or(fallback.as_deref())
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        bili_search::search_with_transport(&keyword, &cookie_text, transport, bili_search::SEARCH_TIMEOUT)
    }
}

impl SourceResolver for BiliAdapter {
    fn resolve(&self, query: &SongQuery) -> Result<Vec<SongDto>, AppError> {
        self.resolve_with_transport(query, &bili_search::UreqSearchTransport)
    }
}

// ---- B 站扫码登录：网络取码 + 纯解析（对齐旧 Python qr_login_start / qr_login_poll） ----

use std::io::Cursor;
use std::time::Duration;

use crate::l0::error::ErrorCode;

const QR_GEN_API: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/generate";
const QR_POLL_API: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/poll";
const QR_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
const QR_REFERER: &str = "https://www.bilibili.com/";

/// 扫码凭据：url 是二维码内容，key 是轮询凭据（不进日志、不进 message）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrStart {
    pub url: String,
    pub key: String,
}

/// 轮询结果：code 对齐旧 Python（0/86101/86090/86038/-1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrPoll {
    pub code: i64,
    pub message: String,
    pub cookies: Vec<(String, String)>,
}

/// 旧 `songgrab_core.py:962` 的 cookie 白名单；DedeUserID 系前缀也收。
const COOKIE_KEEP: &[&str] = &["SESSDATA", "bili_jct", "DedeUserID", "DedeUserID__ckMd5", "sid", "buvid3"];

fn is_cookie_kept(name: &str) -> bool {
    COOKIE_KEEP.contains(&name) || name.starts_with("DedeUserID")
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 只解 `%XX` 与 `+`，不引额外依赖；对齐旧 parse_qsl 口径。
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 从扫码成功返回的 URL query 提取白名单 cookie（纯函数）。
pub fn cookies_from_query(url: &str) -> Vec<(String, String)> {
    let query = url.split_once('?').map(|(_, q)| q.split('#').next().unwrap_or(q)).unwrap_or("");
    let mut out: Vec<(String, String)> = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        let (k, v) = (percent_decode(k), percent_decode(v));
        if !is_cookie_kept(&k) {
            continue;
        }
        if let Some(existing) = out.iter_mut().find(|(n, _)| n == &k) {
            existing.1 = v;
        } else {
            out.push((k, v));
        }
    }
    out
}

/// 解析 generate 接口 JSON（纯函数，可单测）。
pub fn parse_qr_start(text: &str) -> Result<QrStart, AppError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    let code = value.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
    if code != 0 {
        let msg = value.get("message").and_then(|v| v.as_str()).unwrap_or("接口未返回原因");
        return Err(AppError::new(ErrorCode::Other, format!("取二维码失败：{msg}")));
    }
    let data = value.get("data").ok_or_else(|| AppError::new(ErrorCode::Other, "取二维码失败：缺 data"))?;
    let url = data.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let key = data.get("qrcode_key").and_then(|v| v.as_str()).unwrap_or("");
    if url.is_empty() || key.is_empty() {
        return Err(AppError::new(ErrorCode::Other, "取二维码失败：url 或 key 为空"));
    }
    Ok(QrStart { url: url.to_owned(), key: key.to_owned() })
}

/// 解析 poll 接口 JSON（纯函数，可单测）；只在 code==0 时提取 cookie。
pub fn parse_qr_poll(text: &str) -> QrPoll {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return QrPoll { code: -1, message: "轮询返回非 JSON".into(), cookies: vec![] },
    };
    let code = value.get("code").and_then(|v| v.as_i64())
        .or_else(|| value.get("data").and_then(|d| d.get("code")).and_then(|v| v.as_i64()))
        .unwrap_or(-1);
    let message = value.get("message").and_then(|v| v.as_str())
        .or_else(|| value.get("data").and_then(|d| d.get("message")).and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_owned();
    let cookies = if code == 0 {
        value.get("data").and_then(|d| d.get("url")).and_then(|v| v.as_str())
            .map(cookies_from_query).unwrap_or_default()
    } else {
        vec![]
    };
    QrPoll { code, message, cookies }
}

/// 状态码转人话（对齐旧 GUI 的四态）。
pub fn qr_status_text(code: i64) -> &'static str {
    match code {
        0 => "登录成功",
        86101 => "等待扫码",
        86090 => "已扫码，请在手机上确认",
        86038 => "二维码已过期，请重新获取",
        _ => "网络异常，请重试",
    }
}

/// 生成二维码 PNG 的 data URI（纯函数，可单测）。
pub fn qr_png_data_uri(text: &str) -> Result<String, AppError> {
    let code = qrcode::QrCode::new(text)
        .map_err(|e| AppError::new(ErrorCode::Other, format!("二维码生成失败：{e}")))?;
    let img = code.render::<image::Luma<u8>>().quiet_zone(false).min_dimensions(220, 220).build();
    let mut buf = Vec::new();
    image::DynamicImage::ImageLuma8(img)
        .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
        .map_err(|e| AppError::new(ErrorCode::Io, format!("二维码编码失败：{e}")))?;
    Ok(format!("data:image/png;base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, buf)))
}

/// 网络：取二维码（GET generate，期望 10 秒）。
pub fn qr_start_request() -> Result<QrStart, AppError> {
    let resp = ureq::get(QR_GEN_API)
        .set("User-Agent", QR_UA)
        .set("Referer", QR_REFERER)
        .set("Accept", "application/json")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| AppError::new(ErrorCode::Other, format!("取二维码失败：{e}")))?;
    let text = resp.into_string()
        .map_err(|e| AppError::new(ErrorCode::Io, format!("取二维码失败：{e}")))?;
    parse_qr_start(&text)
}

/// 网络：轮询扫码（GET poll，query 参数走 ureq 编码，不手拼）。
pub fn qr_poll_request(key: &str) -> Result<QrPoll, AppError> {
    let resp = ureq::get(QR_POLL_API)
        .query("qrcode_key", key)
        .set("User-Agent", QR_UA)
        .set("Referer", QR_REFERER)
        .set("Accept", "application/json")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| AppError::new(ErrorCode::Other, format!("轮询失败：{e}")))?;
    let text = resp.into_string()
        .map_err(|e| AppError::new(ErrorCode::Io, format!("轮询失败：{e}")))?;
    Ok(parse_qr_poll(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::error::ErrorCode;
    use std::cell::RefCell;
    use std::time::Duration;

    use super::super::bili_search::{SearchHttpResponse, SearchTransport, TransportError};

    const VIEW: &str = r#"{
        "bvid":"BV1xx","title":"星河万里","owner":{"name":"ROM邢锐"},"duration":215.5,"pic":"http://pic"
    }"#;

    struct FakeSearch {
        body: String,
        url: RefCell<String>,
        headers: RefCell<Vec<(String, String)>>,
    }

    impl FakeSearch {
        fn new(body: &str) -> Self {
            Self {
                body: body.to_owned(),
                url: RefCell::new(String::new()),
                headers: RefCell::new(Vec::new()),
            }
        }
    }

    impl SearchTransport for FakeSearch {
        fn get(
            &self,
            url: &str,
            headers: &[(&'static str, String)],
            _timeout: Duration,
        ) -> Result<SearchHttpResponse, TransportError> {
            *self.url.borrow_mut() = url.to_owned();
            *self.headers.borrow_mut() = headers
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect();
            Ok(SearchHttpResponse { status: 200, body: self.body.clone() })
        }
    }

    #[test]
    fn view_json_maps_to_song_without_faking_album() {
        let song = ingest_view_json(VIEW).expect("ok");
        assert_eq!(song.name, "星河万里");
        assert_eq!(song.artist, "ROM邢锐");
        assert_eq!(song.album, "");
        assert_eq!(song.source.as_ref().map(|s| s.platform.as_str()), Some("bilibili"));
    }

    #[test]
    fn empty_view_json_is_not_found() {
        let err = ingest_view_json("{}").expect_err("err");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }

    const SEARCH_BODY: &str = r#"{"code":0,"data":{"result":[
        {"bvid":"BV1xx","title":"星河万里","author":"ROM邢锐","duration":"3:35","play":1234,"typename":"音乐综合","videos":1}
    ]}}"#;

    #[test]
    fn resolve_through_builtin_engine_parses_candidates() {
        let fake = FakeSearch::new(SEARCH_BODY);
        let a = BiliAdapter::default();
        let songs = a.resolve_with_transport(&SongQuery::new("星河万里", None), &fake).expect("ok");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].id, "BV1xx");
        assert_eq!(songs[0].duration, 215.0);
    }

    #[test]
    fn resolve_includes_artist_in_keyword() {
        let fake = FakeSearch::new(SEARCH_BODY);
        let a = BiliAdapter::default();
        let _ = a.resolve_with_transport(&SongQuery::new("星河万里", Some("ROM邢锐")), &fake).expect("ok");
        assert_eq!(*fake.url.borrow(), bili_search::build_search_url("星河万里 ROM邢锐"), "手写作者应进入搜索词");
    }

    #[test]
    fn resolve_passes_only_bilibili_cookie_from_file() {
        let path = std::env::temp_dir().join(format!("sg_bili_search_cookie_{}.txt", std::process::id()));
        std::fs::write(&path, ".bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tbili-secret\n.music.163.com\tTRUE\t/\tFALSE\t0\tMUSIC_U\tnetease-secret\n").expect("write");
        let fake = FakeSearch::new(SEARCH_BODY);
        let a = BiliAdapter { cookie_file: Some(path.clone()) };
        let _ = a.resolve_with_transport(&SongQuery::new("星河万里", None), &fake).expect("ok");
        let _ = std::fs::remove_file(&path);
        let headers = fake.headers.borrow().clone();
        let cookie = headers.iter().find(|(k, _)| k == "Cookie").map(|(_, v)| v.as_str());
        assert_eq!(cookie, Some("SESSDATA=bili-secret"));
        assert!(fake.url.borrow().starts_with(bili_search::SEARCH_API));
    }

    #[test]
    fn qr_parse_start_ok_and_rejects_nonzero() {
        let ok = r#"{"code":0,"data":{"url":"https://x/qr","qrcode_key":"k123"}}"#;
        let s = parse_qr_start(ok).expect("ok");
        assert_eq!(s.url, "https://x/qr");
        assert_eq!(s.key, "k123");
        let bad = r#"{"code":-400,"message":"参数错"}"#;
        assert!(parse_qr_start(bad).is_err());
        assert!(parse_qr_start("{}").is_err());
    }

    #[test]
    fn qr_poll_status_and_cookie_whitelist() {
        let waiting = r#"{"code":86101,"message":"未扫码"}"#;
        let p = parse_qr_poll(waiting);
        assert_eq!(p.code, 86101);
        assert!(p.cookies.is_empty());
        let ok = r#"{"code":0,"data":{"url":"https://x/?SESSDATA=abc%2C1&bili_jct=xyz&other=no&DedeUserID=42","message":""}}"#;
        let p = parse_qr_poll(ok);
        assert_eq!(p.code, 0);
        assert_eq!(p.cookies, vec![
            ("SESSDATA".to_owned(), "abc,1".to_owned()),
            ("bili_jct".to_owned(), "xyz".to_owned()),
            ("DedeUserID".to_owned(), "42".to_owned()),
        ]);
    }

    #[test]
    fn qr_status_text_maps_four_states() {
        assert_eq!(qr_status_text(0), "登录成功");
        assert_eq!(qr_status_text(86101), "等待扫码");
        assert_eq!(qr_status_text(86090), "已扫码，请在手机上确认");
        assert_eq!(qr_status_text(86038), "二维码已过期，请重新获取");
        assert_eq!(qr_status_text(999), "网络异常，请重试");
    }

    #[test]
    fn qr_png_data_uri_is_png_base64() {
        let uri = qr_png_data_uri("https://example.com/qr").expect("ok");
        assert!(uri.starts_with("data:image/png;base64,"), "{}", &uri[..24]);
        assert!(uri.len() > 200, "二维码 PNG 不应为空");
    }

    #[test]
    fn qr_poll_bad_json_is_network_error() {
        let p = parse_qr_poll("not json");
        assert_eq!(p.code, -1);
        assert!(p.cookies.is_empty());
    }
}
