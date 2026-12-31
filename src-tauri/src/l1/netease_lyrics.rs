//! 网易云在线歌词（LRC）纯 Rust 实现 —— 补齐内置版缺失的 `LinkResolver::lyrics`。
//!
//! 内置版 `NeteaseLinkResolver` 此前只实现 `resolve_link`，`lyrics()` 走 L2 默认
//! `Ok(None)`，导致「下载成功但在线歌词静默消失且日志无痕迹」。本文件补上真实实现：
//! WeAPI `/weapi/song/lyric`（端点字符串与旧 `netease-cli.exe`、music-lib
//! `netease/lyric.go` 一致），复用本仓已有的 `encrypt_weapi` / `weapi_form_body` /
//! `eapi_post_headers` / `ResolveTransport`，不新增 crate、不复制档位阶梯。
//!
//! Cookie 仍只读网易独立口径（`load_netease_cookie_text`），绝不碰 B站 cookies.txt。
//! 单测走 FakeTransport，默认不联网。

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;

use super::netease_resolve::{
    eapi_post_headers, load_netease_cookie_text, weapi_form_body, ResolveTransport,
    UreqResolveTransport,
};
use super::netease_search::{
    encrypt_weapi, NeteaseHttpResponse, TransportError, REQUEST_TIMEOUT,
};

/// 旧 netease-cli 与 music-lib netease/lyric.go 使用的在线歌词端点。
pub const LYRIC_API: &str = "https://music.163.com/weapi/song/lyric";

/// 对齐 music-lib `netease/lyric.go` 的 reqData（encoding/json 对 map 按键名排序）。
/// `csrf_token` 为空串，id 为字符串，其余版本标记均为 -1（要原文 LRC）。
pub fn lyric_payload(id: &str) -> Result<String, AppError> {
    let id = id.trim();
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AppError::new(
            ErrorCode::Other,
            "netease lyrics usage: song id must be numeric",
        ));
    }
    let quoted = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".to_owned());
    Ok(format!(
        r#"{{"csrf_token":"","id":{quoted},"lv":-1,"rv":-1,"tv":-1,"yv":-1}}"#
    ))
}

/// 解析 `/weapi/song/lyric` 响应：只取 `lrc.lyric` 原文；无歌词返回 Ok(None)，
/// 不把 `code != 200` 或空 `lrc` 伪造成功，也不吞掉非法 JSON。
pub fn parse_lyric_json(body: &str) -> Result<Option<String>, AppError> {
    let value: Value = serde_json::from_str(body)
        .map_err(|err| AppError::new(ErrorCode::Json, format!("netease lyric json: {err}")))?;
    if let Some(code) = value.get("code").and_then(Value::as_i64) {
        if code != 200 {
            return Err(AppError::new(
                ErrorCode::Other,
                format!("netease lyric api error: code {code}"),
            ));
        }
    }
    let text = value
        .get("lrc")
        .and_then(|lrc| lrc.get("lyric"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if text.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

fn map_transport_error(err: TransportError) -> AppError {
    match err {
        TransportError::Timeout(detail) => AppError::new(
            ErrorCode::Other,
            format!("http post failed: request timed out: {}", mask_log(&detail)),
        ),
        TransportError::Network(detail) => AppError::new(
            ErrorCode::Other,
            format!("http post failed: {}", mask_log(&detail)),
        ),
    }
}

/// 可注入传输层的歌词获取：单测用假实现，生产用 `UreqResolveTransport`。
pub fn fetch_lyrics_with_transport<T: ResolveTransport + ?Sized>(
    id: &str,
    cookie: &str,
    transport: &T,
    timeout: Duration,
) -> Result<Option<String>, AppError> {
    let payload = lyric_payload(id)?;
    let (params, enc_sec_key) = encrypt_weapi(&payload)?;
    let body = weapi_form_body(&params, &enc_sec_key);
    let headers = eapi_post_headers(cookie);
    let response: NeteaseHttpResponse = transport
        .post(LYRIC_API, &headers, &body, timeout)
        .map_err(map_transport_error)?;
    if response.status != 200 {
        return Err(AppError::new(
            ErrorCode::Other,
            format!("http post failed: status {}", response.status),
        ));
    }
    parse_lyric_json(&response.body)
}

/// 联网入口：读网易独立 Cookie，走真实 ureq 传输层。
pub fn fetch_netease_lyrics(
    id: &str,
    cookie_file: Option<&Path>,
) -> Result<Option<String>, AppError> {
    let cookie = load_netease_cookie_text(cookie_file);
    fetch_lyrics_with_transport(id, &cookie, &UreqResolveTransport, REQUEST_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    type LrcCall = (String, Vec<(String, String)>, String);

    #[derive(Default)]
    struct FakeTransport {
        result: Option<Result<NeteaseHttpResponse, TransportError>>,
        calls: RefCell<Vec<LrcCall>>,
    }

    impl ResolveTransport for FakeTransport {
        fn get(
            &self,
            _url: &str,
            _headers: &[(&'static str, String)],
            _timeout: Duration,
        ) -> Result<NeteaseHttpResponse, TransportError> {
            Ok(NeteaseHttpResponse { status: 200, body: "{}".to_owned() })
        }
        fn post(
            &self,
            url: &str,
            headers: &[(&'static str, String)],
            body: &str,
            _timeout: Duration,
        ) -> Result<NeteaseHttpResponse, TransportError> {
            self.calls.borrow_mut().push((
                url.to_owned(),
                headers.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect(),
                body.to_owned(),
            ));
            self.result.clone().unwrap_or_else(|| {
                Ok(NeteaseHttpResponse { status: 200, body: "{}".to_owned() })
            })
        }
    }

    fn ok(body: &str) -> Option<Result<NeteaseHttpResponse, TransportError>> {
        Some(Ok(NeteaseHttpResponse { status: 200, body: body.to_owned() }))
    }

    #[test]
    fn payload_matches_music_lib_reqdata() {
        let p = lyric_payload("3416268491").expect("numeric id ok");
        assert_eq!(p, r#"{"csrf_token":"","id":"3416268491","lv":-1,"rv":-1,"tv":-1,"yv":-1}"#);
        assert!(lyric_payload("").is_err());
        assert!(lyric_payload("BV1xx411c7mD").is_err());
    }

    #[test]
    fn parses_lrc_text_without_trimming() {
        let body = r#"{"code":200,"lrc":{"lyric":"[00:00.00]词\n[00:05.00]词2\n"}}"#;
        assert_eq!(
            parse_lyric_json(body).expect("ok"),
            Some("[00:00.00]词\n[00:05.00]词2\n".to_owned())
        );
    }

    #[test]
    fn empty_or_missing_lrc_is_none_not_faked() {
        assert_eq!(parse_lyric_json(r#"{"code":200,"lrc":{"lyric":""}}"#).expect("ok"), None);
        assert_eq!(parse_lyric_json(r#"{"code":200}"#).expect("ok"), None);
        assert_eq!(parse_lyric_json("{}").expect("ok"), None);
    }

    #[test]
    fn api_code_and_bad_json_are_errors() {
        let err = parse_lyric_json(r#"{"code":-460}"#).expect_err("err");
        assert_eq!(err.code(), ErrorCode::Other);
        let err = parse_lyric_json("{bad").expect_err("err");
        assert_eq!(err.code(), ErrorCode::Json);
    }

    #[test]
    fn fetch_posts_weapi_form_to_lyric_endpoint() {
        let t = FakeTransport { result: ok(r#"{"code":200,"lrc":{"lyric":"[00:00.00]词"}}"#), ..Default::default() };
        let out = fetch_lyrics_with_transport("123", "", &t, REQUEST_TIMEOUT).expect("ok");
        assert_eq!(out.as_deref(), Some("[00:00.00]词"));
        let calls = t.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, LYRIC_API);
        assert!(calls[0].2.starts_with("encSecKey="));
        assert!(calls[0].2.contains("&params="));
        assert!(calls[0].1.iter().any(|(k, v)| k == "Content-Type" && v == "application/x-www-form-urlencoded"));
        assert!(calls[0].1.iter().any(|(k, _)| k == "Referer"));
    }

    #[test]
    fn cookie_goes_to_header_not_to_form_body() {
        let t = FakeTransport { result: ok("{}"), ..Default::default() };
        let _ = fetch_lyrics_with_transport("123", "MUSIC_U=secret", &t, REQUEST_TIMEOUT);
        let calls = t.calls.borrow();
        assert!(calls[0].1.iter().any(|(k, v)| k == "Cookie" && v == "MUSIC_U=secret"));
        assert!(!calls[0].2.contains("secret"));
    }

    #[test]
    fn non_200_and_transport_error_map_to_app_error() {
        let t = FakeTransport { result: Some(Ok(NeteaseHttpResponse { status: 403, body: String::new() })), ..Default::default() };
        let err = fetch_lyrics_with_transport("123", "", &t, REQUEST_TIMEOUT).expect_err("err");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(err.message().contains("403"));

        let t2 = FakeTransport {
            result: Some(Err(TransportError::Timeout("cookie=abc timeout".to_owned()))),
            ..Default::default()
        };
        let err = fetch_lyrics_with_transport("123", "", &t2, REQUEST_TIMEOUT).expect_err("err");
        assert!(err.message().contains("***"), "遮罩生效: {}", err.message());
        assert!(!err.message().contains("abc"));
    }
}
