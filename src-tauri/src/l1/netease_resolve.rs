//! 已接线：网易云取链纯 Rust 实现，由 AppState / SourceRouter 直接装配，替代 Go sidecar 的 resolve 命令。
//!
//! 对齐旧 netease-cli（Go）的 resolve：按档位顺序逐档先 GET 公开接口、再 EAPI POST，
//! 实际返回音频档位经质量阶梯校验通过才接受；结果字段对齐 Go resolveResult。
//! Cookie 只读网易独立文件（显式路径或程序目录 netease_cookie.txt），不碰 B站 cookies.txt。
//! EAPI 复用 netease_search::encrypt_eapi；auto 全档耗尽后的 WeAPI 回退复用同文件的 encrypt_weapi。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;
use crate::l2::traits::{LinkResolver, ResolvedLink};

use super::netease_search::{
    encrypt_eapi, encrypt_weapi, load_cookie_text, normalize_netease_cookie, NeteaseHttpResponse,
    NeteaseTransport, TransportError, UreqNeteaseTransport, REFERER, REQUEST_TIMEOUT, USER_AGENT,
};
#[cfg(test)]
use super::netease_search::{rsa_encrypt_secret, weapi_params_with_key};

pub const PUBLIC_DOWNLOAD_API: &str = "https://music.163.com/api/song/enhance/player/url/v1";
pub const EAPI_DOWNLOAD_API: &str = "https://interface3.music.163.com/eapi/song/enhance/player/url/v1";
/// Go DownloadAPI：auto 全档耗尽后的 WeAPI 回退端点。
pub const WEAPI_DOWNLOAD_API: &str = "http://music.163.com/weapi/song/enhance/player/url";
/// 网易独立 Cookie 文件名：与 B站 cookies.txt 完全分开。
pub const NETEASE_COOKIE_FILE_NAME: &str = "netease_cookie.txt";

const PUBLIC_USER_AGENT: &str = "Mozilla/5.0";
const DOWNLOAD_CACHE_TTL: Duration = Duration::from_secs(600);
const DOWNLOAD_CACHE_MAX: usize = 256;
const EXPIRES_TTL_SECS: i64 = 600;
const USAGE_EMPTY_ID_MESSAGE: &str = "netease resolve usage: song id is empty";
const EXIT_USAGE: i32 = 2;
const WEAPI_NO_URL_MESSAGE: &str = "download url not found (might be vip or copyright restricted)";

const AUTO_LEVELS: [&str; 10] = [
    "jymaster", "sky", "jyeffect", "vivid", "dolby", "hires", "lossless", "exhigh", "higher",
    "standard",
];

const EAPI_PC_HEADER: &str = r#"{"os":"pc","appver":"8.9.70","osver":"","deviceId":"pyncm!","requestId":"12345678"}"#;
const EAPI_ANDROID_HEADER: &str = r#"{"os":"android","appver":"9.5.61","osver":"","deviceId":"pyncm!","requestId":"12345678"}"#;

const CHINA_IP_PREFIXES: [[u8; 2]; 9] = [
    [116, 255],
    [116, 228],
    [218, 192],
    [124, 0],
    [14, 132],
    [183, 14],
    [58, 14],
    [113, 116],
    [120, 230],
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct DownloadStream {
    url: String,
    ext: String,
    bitrate: i64,
    level: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DownloadStage {
    Public,
    Eapi,
}

impl DownloadStage {
    fn json_error_prefix(self) -> &'static str {
        match self {
            Self::Public => "public download json parse error",
            Self::Eapi => "eapi json parse error",
        }
    }

    fn no_url_error(self) -> &'static str {
        match self {
            Self::Public => "public download url not found",
            Self::Eapi => "eapi download url not found",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Public => "public download",
            Self::Eapi => "eapi download",
        }
    }

    fn http_prefix(self) -> &'static str {
        match self {
            Self::Public => "http request failed",
            Self::Eapi => "http post failed",
        }
    }
}

/// 可注入传输层：公开接口 GET、EAPI POST；真实实现走 ureq，单测用假实现不联网。
pub trait ResolveTransport {
    fn get(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        timeout: Duration,
    ) -> Result<NeteaseHttpResponse, TransportError>;

    fn post(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        body: &str,
        timeout: Duration,
    ) -> Result<NeteaseHttpResponse, TransportError>;
}

pub struct UreqResolveTransport;

fn classify_transport_detail(detail: &str) -> TransportError {
    let masked = mask_log(detail);
    let lowered = masked.to_ascii_lowercase();
    if lowered.contains("timed out") || lowered.contains("timeout") {
        TransportError::Timeout(masked)
    } else {
        TransportError::Network(masked)
    }
}

impl ResolveTransport for UreqResolveTransport {
    fn get(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        timeout: Duration,
    ) -> Result<NeteaseHttpResponse, TransportError> {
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
                Ok(NeteaseHttpResponse { status, body })
            }
            Err(ureq::Error::Status(code, _resp)) => Ok(NeteaseHttpResponse {
                status: code,
                body: String::new(),
            }),
            Err(ureq::Error::Transport(err)) => Err(classify_transport_detail(&err.to_string())),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        body: &str,
        timeout: Duration,
    ) -> Result<NeteaseHttpResponse, TransportError> {
        UreqNeteaseTransport.post(url, headers, body, timeout)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NormalizedQuality {
    Auto,
    Preview,
    Low,
    Standard,
    Higher,
    High,
    Lossless,
    HiRes,
    Ultra,
    Spatial,
    Vivid,
    Atmos,
    Atmos51,
    Master,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioQuality {
    Master,
    Spatial,
    Vivid,
    Atmos,
    HiRes,
    Lossless,
    High,
    Higher,
    Standard,
    Low,
}

impl AudioQuality {
    fn rank(self) -> u8 {
        match self {
            Self::Master => 9,
            Self::Spatial => 8,
            Self::Vivid => 7,
            Self::Atmos => 6,
            Self::HiRes => 5,
            Self::Lossless => 4,
            Self::High => 3,
            Self::Higher => 2,
            Self::Standard => 1,
            Self::Low => 0,
        }
    }
}

/// 对齐 Go model.NormalizeAudioQuality：规范值与码率别名归一；未知返回 None。
fn normalize_quality(value: &str) -> Option<NormalizedQuality> {
    match value.trim().to_lowercase().as_str() {
        "auto" | "" => Some(NormalizedQuality::Auto),
        "preview" | "sample" | "trial" | "try" => Some(NormalizedQuality::Preview),
        "low" | "64" | "64k" | "lq" => Some(NormalizedQuality::Low),
        "standard" | "128" | "128k" | "m500" | "pq" => Some(NormalizedQuality::Standard),
        "higher" | "192" | "192k" | "medium" => Some(NormalizedQuality::Higher),
        "high" | "320" | "320k" | "m800" | "hq" | "exhigh" | "highest" => {
            Some(NormalizedQuality::High)
        }
        "lossless" | "flac" | "f000" => Some(NormalizedQuality::Lossless),
        "hires" | "hi_res" | "hi-res" | "24bit" | "sq" | "zq" | "zq24" => {
            Some(NormalizedQuality::HiRes)
        }
        "ultra" | "640" | "640k" | "ogg" | "o801" => Some(NormalizedQuality::Ultra),
        "spatial" | "sky" | "jyeffect" => Some(NormalizedQuality::Spatial),
        "vivid" => Some(NormalizedQuality::Vivid),
        "atmos" | "q000" | "dolby" => Some(NormalizedQuality::Atmos),
        "atmos_51" | "spatial_51" | "5.1" | "q001" => Some(NormalizedQuality::Atmos51),
        "master" | "ai00" | "zq32" | "jymaster" => Some(NormalizedQuality::Master),
        _ => None,
    }
}

/// 对齐 Go neteaseLevelsForQuality：只有 9 个网易候选档位有 level 阶梯。
fn levels_for_quality(quality: NormalizedQuality) -> Option<&'static [&'static str]> {
    match quality {
        NormalizedQuality::Master => Some(&["jymaster"]),
        NormalizedQuality::Spatial => Some(&["sky", "jyeffect"]),
        NormalizedQuality::Vivid => Some(&["vivid"]),
        NormalizedQuality::Atmos => Some(&["dolby"]),
        NormalizedQuality::HiRes => Some(&["hires"]),
        NormalizedQuality::Lossless => Some(&["lossless"]),
        NormalizedQuality::High => Some(&["exhigh"]),
        NormalizedQuality::Higher => Some(&["higher"]),
        NormalizedQuality::Standard => Some(&["standard"]),
        _ => None,
    }
}

/// 对齐 Go preferredDownloadLevels：netease_level 非空优先，其次 level；只认 10 个网易 level。
fn preferred_download_levels(
    netease_level: Option<&str>,
    level: Option<&str>,
) -> Vec<&'static str> {
    let first = netease_level.unwrap_or("").trim().to_lowercase();
    let chosen = if first.is_empty() {
        level.unwrap_or("").trim().to_lowercase()
    } else {
        first
    };
    match chosen.as_str() {
        "standard" => vec!["standard"],
        "higher" => vec!["higher"],
        "exhigh" => vec!["exhigh"],
        "lossless" => vec!["lossless"],
        "hires" => vec!["hires"],
        "dolby" => vec!["dolby"],
        "vivid" => vec!["vivid"],
        "sky" => vec!["sky"],
        "jyeffect" => vec!["jyeffect"],
        "jymaster" => vec!["jymaster"],
        _ => AUTO_LEVELS.to_vec(),
    }
}

/// 对齐 Go neteaseQualityForLevel / neteaseAudioQuality 的 level 直判分支。
fn quality_for_level(level: &str) -> Option<AudioQuality> {
    match level.trim().to_lowercase().as_str() {
        "jymaster" => Some(AudioQuality::Master),
        "sky" | "jyeffect" => Some(AudioQuality::Spatial),
        "vivid" => Some(AudioQuality::Vivid),
        "dolby" => Some(AudioQuality::Atmos),
        "hires" => Some(AudioQuality::HiRes),
        "lossless" => Some(AudioQuality::Lossless),
        "exhigh" => Some(AudioQuality::High),
        "higher" => Some(AudioQuality::Higher),
        "standard" => Some(AudioQuality::Standard),
        _ => None,
    }
}

/// 对齐 Go neteaseAudioQuality：响应 level 优先，未知时按 ext / 码率阈值兜底。
fn audio_quality(bitrate: i64, ext: &str, level: &str) -> AudioQuality {
    if let Some(quality) = quality_for_level(level) {
        return quality;
    }
    let ext = ext.trim().to_lowercase();
    let ext = ext.as_str();
    if ext == "wav" && bitrate >= 2_000_000 {
        AudioQuality::Master
    } else if (ext == "flac" || ext == "wav") && bitrate >= 1_000_000 {
        AudioQuality::HiRes
    } else if ext == "flac" || ext == "wav" || bitrate >= 700_000 {
        AudioQuality::Lossless
    } else if bitrate >= 280_000 {
        AudioQuality::High
    } else if bitrate >= 160_000 {
        AudioQuality::Higher
    } else if bitrate >= 96_000 {
        AudioQuality::Standard
    } else {
        AudioQuality::Low
    }
}

/// 对齐 Go neteaseQualityAtLeast：实际 rank ≥ 请求 rank，且请求档位必须有效。
fn quality_at_least(actual: AudioQuality, requested: AudioQuality) -> bool {
    let requested_rank = requested.rank();
    requested_rank > 0 && actual.rank() >= requested_rank
}

fn first_non_empty<'a>(first: &'a str, second: &'a str) -> &'a str {
    if !first.trim().is_empty() {
        first
    } else if !second.trim().is_empty() {
        second
    } else {
        ""
    }
}

/// 对齐 Go normalizeNeteaseAudioType：显式 flac/mp3/m4a/wav 原样（小写）；否则 lossless/hires 兜底 flac。
fn normalize_audio_type(audio_type: &str, actual_level: &str) -> String {
    let stripped = audio_type.strip_prefix('.').unwrap_or(audio_type);
    let lowered = stripped.trim().to_lowercase();
    if matches!(lowered.as_str(), "flac" | "mp3" | "m4a" | "wav") {
        return lowered;
    }
    match actual_level.trim().to_lowercase().as_str() {
        "lossless" | "hires" => "flac".to_owned(),
        _ => String::new(),
    }
}

/// 对齐 Go neteasePublicEncodeType：高档无损类请求 flac，其余（含 mp3 档与 vivid）请求 mp3。
fn public_encode_type(level: &str) -> &'static str {
    match level.trim().to_lowercase().as_str() {
        "lossless" | "hires" | "dolby" | "sky" | "jymaster" | "jyeffect" => "flac",
        _ => "mp3",
    }
}

/// 对齐 Go getEAPIDownloadURL：vivid 走 Android 头 + mp3，其余走 PC 头 + flac。
fn eapi_encode_and_header(level: &str) -> (&'static str, &'static str) {
    if level.trim().eq_ignore_ascii_case("vivid") {
        ("mp3", EAPI_ANDROID_HEADER)
    } else {
        ("flac", EAPI_PC_HEADER)
    }
}

fn query_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 对齐 Go getPublicDownloadURL 的 URL 构造：url.Values.Encode 按键名排序（encodeType, ids, level）。
fn build_public_download_url(song_id: &str, level: &str) -> String {
    let ids = format!("[{song_id}]");
    format!(
        "{}?encodeType={}&ids={}&level={}",
        PUBLIC_DOWNLOAD_API,
        query_escape(public_encode_type(level)),
        query_escape(&ids),
        query_escape(level)
    )
}

fn public_get_headers(cookie: &str) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("User-Agent", PUBLIC_USER_AGENT.to_owned()),
        ("Referer", REFERER.to_owned()),
    ];
    if !cookie.is_empty() {
        headers.push(("Cookie", cookie.to_owned()));
    }
    headers
}

pub(crate) fn eapi_post_headers(cookie: &str) -> Vec<(&'static str, String)> {
    let ip = random_china_ip();
    let mut headers = vec![
        ("User-Agent", USER_AGENT.to_owned()),
        ("Referer", REFERER.to_owned()),
        ("Content-Type", "application/x-www-form-urlencoded".to_owned()),
        ("X-Forwarded-For", ip.clone()),
        ("X-Real-IP", ip),
    ];
    if !cookie.is_empty() {
        headers.push(("Cookie", cookie.to_owned()));
    }
    headers
}

fn random_china_ip() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = nanos
        ^ ((std::process::id() as u64) << 32)
        ^ COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    if state == 0 {
        state = 0x9E37_79B9_7F4A_7C15;
    }
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state & 0xff) as u8
    };
    let prefix = CHINA_IP_PREFIXES[(next() as usize) % CHINA_IP_PREFIXES.len()];
    format!(
        "{}.{}.{}.{}",
        prefix[0],
        prefix[1],
        (next() % 254) + 1,
        (next() % 254) + 1
    )
}

/// 对齐 Go getEAPIDownloadURL 的 payload（encoding/json 对 map 按键名排序）。
fn eapi_payload_for(song_id: &str, level: &str) -> Result<String, AppError> {
    let id_num: i64 = song_id
        .parse::<i64>()
        .map_err(|err| AppError::new(ErrorCode::Other, format!("invalid song id: {err}")))?;
    let (encode_type, header) = eapi_encode_and_header(level);
    let encode_type_literal =
        serde_json::to_string(encode_type).unwrap_or_else(|_| "\"\"".to_owned());
    let header_literal = serde_json::to_string(header).unwrap_or_else(|_| "\"\"".to_owned());
    let level_literal = serde_json::to_string(level).unwrap_or_else(|_| "\"\"".to_owned());
    Ok(format!(
        "{{\"encodeType\":{encode_type_literal},\"header\":{header_literal},\"ids\":[{id_num}],\"level\":{level_literal}}}"
    ))
}

/// 对齐 Go download.go 的 br / expectedBr：默认 320000 且不校验响应 br；
/// 单档 standard/higher/exhigh 分别 128000/192000/320000 并强校验响应 br。
fn weapi_fallback_br(levels: &[&str]) -> (i64, i64) {
    if levels.len() == 1 {
        match levels[0] {
            "standard" => (128_000, 128_000),
            "higher" => (192_000, 192_000),
            "exhigh" => (320_000, 320_000),
            _ => (320_000, 0),
        }
    } else {
        (320_000, 0)
    }
}

/// 对齐 Go json.Marshal(map[string]interface{}{"ids": []string{songID}, "br": br}) 按键排序的键序。
fn weapi_payload_for(song_id: &str, br: i64) -> String {
    let id = serde_json::to_string(song_id).unwrap_or_else(|_| "\"\"".to_owned());
    format!("{{\"br\":{br},\"ids\":[{id}]}}")
}

/// 对齐 Go url.Values.Encode() 按键排序：encSecKey 在 params 之前。
pub(crate) fn weapi_form_body(params: &str, enc_sec_key: &str) -> String {
    format!(
        "encSecKey={}&params={}",
        query_escape(enc_sec_key),
        query_escape(params)
    )
}

#[derive(Debug, Deserialize)]
struct RawWeapiDownloadEnvelope {
    #[serde(default)]
    data: Option<Vec<Option<RawWeapiDownloadItem>>>,
}

#[derive(Debug, Deserialize)]
struct RawWeapiDownloadItem {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    br: Option<i64>,
}

/// 对齐 Go download.go 的 WeAPI 响应解析与 br 偏差校验。
fn parse_weapi_download_json(body: &str, expected_br: i64) -> Result<String, AppError> {
    let json_error = |err: serde_json::Error| {
        AppError::new(ErrorCode::Json, format!("json parse error: {err}"))
    };
    let value: serde_json::Value = serde_json::from_str(body).map_err(json_error)?;
    let envelope = match value {
        serde_json::Value::Null => RawWeapiDownloadEnvelope { data: None },
        serde_json::Value::Object(_) => {
            serde_json::from_value::<RawWeapiDownloadEnvelope>(value).map_err(json_error)?
        }
        _ => {
            return Err(AppError::new(
                ErrorCode::Json,
                "json parse error: expected a JSON object response",
            ));
        }
    };
    let item = envelope
        .data
        .and_then(|items| items.into_iter().next())
        .flatten();
    let Some(item) = item else {
        return Err(AppError::new(ErrorCode::NotFound, WEAPI_NO_URL_MESSAGE));
    };
    let url = item.url.unwrap_or_default();
    if url.is_empty() {
        return Err(AppError::new(ErrorCode::NotFound, WEAPI_NO_URL_MESSAGE));
    }
    if expected_br > 0 {
        if let Some(actual_br) = item.br {
            if actual_br > 0 && actual_br != expected_br {
                return Err(AppError::new(
                    ErrorCode::Other,
                    format!("netease returned {actual_br} bps instead of requested {expected_br} bps"),
                ));
            }
        }
    }
    Ok(url)
}

fn resolve_weapi_fallback<T: ResolveTransport>(
    id: &str,
    levels: &[&str],
    cookie: &str,
    transport: &T,
    timeout: Duration,
) -> Result<String, AppError> {
    let (br, expected_br) = weapi_fallback_br(levels);
    let (params, enc_sec_key) = encrypt_weapi(&weapi_payload_for(id, br))?;
    let body = weapi_form_body(&params, &enc_sec_key);
    let headers = eapi_post_headers(cookie);
    let response = transport
        .post(WEAPI_DOWNLOAD_API, &headers, &body, timeout)
        .map_err(|err| match err {
            TransportError::Timeout(detail) => AppError::new(
                ErrorCode::Other,
                format!("http post failed: request timed out: {}", mask_log(&detail)),
            ),
            TransportError::Network(detail) => AppError::new(
                ErrorCode::Other,
                format!("http post failed: {}", mask_log(&detail)),
            ),
        })?;
    if response.status != 200 {
        return Err(AppError::new(
            ErrorCode::Other,
            format!("http post failed: status {}", response.status),
        ));
    }
    parse_weapi_download_json(&response.body, expected_br)
}

#[derive(Debug, Deserialize)]
struct RawDownloadEnvelope {
    #[serde(default)]
    data: Option<Vec<Option<RawDownloadItem>>>,
}

#[derive(Debug, Deserialize)]
struct RawDownloadItem {
    #[serde(default)]
    url: Option<String>,
    #[serde(default, rename = "type")]
    audio_type: Option<String>,
    #[serde(default)]
    br: Option<i64>,
    #[serde(default)]
    level: Option<String>,
    #[serde(default, rename = "encodeType")]
    encode_type: Option<String>,
    /// Go 结构体解析 code（类型不符会报 JSON 错），但下载链路不据此判定成败。
    #[serde(default, rename = "code")]
    _code: Option<i64>,
}

/// 对齐 Go public/EAPI 响应解析：坏 JSON 报错；缺 data、空数组、空 URL 报无 URL；
/// 响应 level 为空时仅 public 回落请求档位；ext 取 type 优先、其次 encodeType。
fn parse_download_json(
    body: &str,
    stage: DownloadStage,
    fallback_level: Option<&str>,
) -> Result<DownloadStream, AppError> {
    let json_error =
        |err: serde_json::Error| AppError::new(ErrorCode::Json, format!("{}: {err}", stage.json_error_prefix()));
    let value: serde_json::Value = serde_json::from_str(body).map_err(json_error)?;
    let envelope = match value {
        serde_json::Value::Null => RawDownloadEnvelope { data: None },
        serde_json::Value::Object(_) => {
            serde_json::from_value::<RawDownloadEnvelope>(value).map_err(json_error)?
        }
        _ => {
            return Err(AppError::new(
                ErrorCode::Json,
                format!("{}: expected a JSON object response", stage.json_error_prefix()),
            ));
        }
    };
    let item = envelope
        .data
        .and_then(|items| items.into_iter().next())
        .flatten();
    let Some(item) = item else {
        return Err(AppError::new(ErrorCode::NotFound, stage.no_url_error()));
    };
    let url = item.url.unwrap_or_default();
    if url.is_empty() {
        return Err(AppError::new(ErrorCode::NotFound, stage.no_url_error()));
    }
    let mut actual_level = item.level.unwrap_or_default().trim().to_lowercase();
    if actual_level.is_empty() {
        if let Some(fallback) = fallback_level {
            actual_level = fallback.trim().to_lowercase();
        }
    }
    let audio_type = item.audio_type.unwrap_or_default();
    let encode_type = item.encode_type.unwrap_or_default();
    let chosen_type = first_non_empty(&audio_type, &encode_type);
    let ext = normalize_audio_type(chosen_type, &actual_level);
    Ok(DownloadStream {
        url,
        ext,
        bitrate: item.br.unwrap_or(0),
        level: actual_level,
    })
}

fn map_transport_error(stage: DownloadStage, err: TransportError) -> AppError {
    match err {
        TransportError::Timeout(detail) => AppError::new(
            ErrorCode::Other,
            format!("{} request timed out: {}", stage.label(), mask_log(&detail)),
        ),
        TransportError::Network(detail) => AppError::new(
            ErrorCode::Other,
            format!("{} request failed: {}", stage.label(), mask_log(&detail)),
        ),
    }
}

fn http_status_error(stage: DownloadStage, status: u16) -> AppError {
    AppError::new(
        ErrorCode::Other,
        format!("{}: status {status}", stage.http_prefix()),
    )
}

fn get_public_download_url<T: ResolveTransport>(
    song_id: &str,
    level: &str,
    cookie: &str,
    transport: &T,
    timeout: Duration,
) -> Result<DownloadStream, AppError> {
    let url = build_public_download_url(song_id, level);
    let headers = public_get_headers(cookie);
    let response = transport
        .get(&url, &headers, timeout)
        .map_err(|err| map_transport_error(DownloadStage::Public, err))?;
    if response.status != 200 {
        return Err(http_status_error(DownloadStage::Public, response.status));
    }
    parse_download_json(&response.body, DownloadStage::Public, Some(level))
}

fn get_eapi_download_url<T: ResolveTransport>(
    song_id: &str,
    level: &str,
    cookie: &str,
    transport: &T,
    timeout: Duration,
) -> Result<DownloadStream, AppError> {
    let payload = eapi_payload_for(song_id, level)?;
    let params = encrypt_eapi(EAPI_DOWNLOAD_API, &payload);
    let body = format!("params={params}");
    let headers = eapi_post_headers(cookie);
    let response = transport
        .post(EAPI_DOWNLOAD_API, &headers, &body, timeout)
        .map_err(|err| map_transport_error(DownloadStage::Eapi, err))?;
    if response.status != 200 {
        return Err(http_status_error(DownloadStage::Eapi, response.status));
    }
    parse_download_json(&response.body, DownloadStage::Eapi, None)
}

#[derive(Debug, Clone)]
struct CachedDownload {
    url: String,
    ext: String,
    expires_at: Instant,
}

type DownloadCache = Mutex<HashMap<String, CachedDownload>>;

fn download_url_cache() -> &'static DownloadCache {
    static CACHE: OnceLock<DownloadCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Cookie 只参与不可逆的内存摘要，不明文出现在缓存键中；不同登录态仍分桶。
fn cache_key(song_id: &str, levels: &[&str], cookie: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    cookie.hash(&mut hasher);
    format!("{song_id}:{}:{:016x}", levels.join(","), hasher.finish())
}

fn prune_download_cache(cache: &mut HashMap<String, CachedDownload>, key: &str, now: Instant) {
    cache.retain(|_, entry| entry.expires_at > now);
    if cache.contains_key(key) || cache.len() < DOWNLOAD_CACHE_MAX {
        return;
    }
    let oldest = cache
        .iter()
        .min_by_key(|(_, entry)| entry.expires_at)
        .map(|(cached_key, _)| cached_key.clone());
    if let Some(cached_key) = oldest {
        cache.remove(&cached_key);
    }
}

fn get_cached_download(key: &str) -> Option<(String, String)> {
    let now = Instant::now();
    let mut cache = download_url_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let expired = {
        let entry = cache.get(key)?;
        now > entry.expires_at
    };
    if expired {
        cache.remove(key);
        return None;
    }
    cache
        .get(key)
        .map(|entry| (entry.url.clone(), entry.ext.clone()))
}

fn store_cached_download(key: &str, url: &str, ext: &str) {
    if url.trim().is_empty() {
        return;
    }
    let now = Instant::now();
    let mut cache = download_url_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    prune_download_cache(&mut cache, key, now);
    cache.insert(
        key.to_owned(),
        CachedDownload {
            url: url.to_owned(),
            ext: ext.to_owned(),
            expires_at: now + DOWNLOAD_CACHE_TTL,
        },
    );
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Unix 秒 → UTC RFC3339（秒精度，Z 结尾），对齐 Go time.RFC3339。
fn format_rfc3339_utc(epoch_secs: i64) -> String {
    let days = epoch_secs.div_euclid(86_400);
    let secs_of_day = epoch_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year_base = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year_base + 1 } else { year_base };
    (year, month as u32, day as u32)
}

#[derive(Debug)]
struct ResolvePlan {
    levels: Vec<&'static str>,
    allow_fallback: bool,
}

fn unsupported_quality_error(quality: &str) -> AppError {
    AppError::new(
        ErrorCode::Other,
        format!("unsupported netease audio quality: {quality}"),
    )
}

/// 对齐 Go main.go resolve：参数去空白后等于 auto（忽略大小写）走自动；
/// 否则 GetDownloadURLWithQuality：归一后 Auto（含空串）也走自动，其余只取指定档位、不降级。
fn plan_for_quality(quality: &str) -> Result<ResolvePlan, AppError> {
    if quality.trim().eq_ignore_ascii_case("auto") {
        return Ok(ResolvePlan {
            levels: preferred_download_levels(None, None),
            allow_fallback: true,
        });
    }
    let normalized = normalize_quality(quality).ok_or_else(|| unsupported_quality_error(quality))?;
    if normalized == NormalizedQuality::Auto {
        return Ok(ResolvePlan {
            levels: preferred_download_levels(None, None),
            allow_fallback: true,
        });
    }
    let levels = levels_for_quality(normalized).ok_or_else(|| unsupported_quality_error(quality))?;
    Ok(ResolvePlan {
        levels: levels.to_vec(),
        allow_fallback: false,
    })
}

fn collect_cookie_values(cookie: &str, out: &mut Vec<String>) {
    for part in cookie.split(';') {
        if let Some((_, value)) = part.split_once('=') {
            let value = value.trim();
            if value.len() >= 4 {
                out.push(value.to_owned());
            }
        }
    }
}

/// 对齐 Go failWith：原始 Cookie 与补齐客户端标识后的 Cookie 在错误文本里一律替换为 ***；
/// 另把其中较长的单个 Cookie 值也遮罩，避免传输错误里只回显值片段时漏出。
fn sanitize_error(err: AppError, cookie_text: &str, normalized_cookie: &str) -> AppError {
    let mut message = mask_log(err.message());
    let mut secrets: Vec<String> = Vec::new();
    for candidate in [normalized_cookie, cookie_text.trim()] {
        if !candidate.is_empty() {
            secrets.push(candidate.to_owned());
            collect_cookie_values(candidate, &mut secrets);
        }
    }
    secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    secrets.dedup();
    for secret in secrets {
        if message.contains(&secret) {
            message = message.replace(&secret, "***");
        }
    }
    AppError::new(err.code(), message)
}

fn resolve_inner<T: ResolveTransport>(
    id: &str,
    quality: &str,
    cookie: &str,
    transport: &T,
    timeout: Duration,
    now_secs: i64,
) -> Result<ResolvedLink, AppError> {
    if id.trim().is_empty() {
        return Err(AppError::new(ErrorCode::Other, USAGE_EMPTY_ID_MESSAGE));
    }
    let plan = plan_for_quality(quality)?;
    let key = cache_key(id, &plan.levels, cookie);
    let expires_at = format_rfc3339_utc(now_secs + EXPIRES_TTL_SECS);
    if let Some((url, ext)) = get_cached_download(&key) {
        return Ok(ResolvedLink {
            url,
            ext,
            bitrate: 0,
            level: quality.to_owned(),
            expires_at,
        });
    }
    for level in &plan.levels {
        for stage in [DownloadStage::Public, DownloadStage::Eapi] {
            let attempt = match stage {
                DownloadStage::Public => get_public_download_url(id, level, cookie, transport, timeout),
                DownloadStage::Eapi => get_eapi_download_url(id, level, cookie, transport, timeout),
            };
            let Ok(stream) = attempt else { continue };
            if stream.url.is_empty() {
                continue;
            }
            let Some(requested) = quality_for_level(level) else {
                continue;
            };
            let actual = audio_quality(stream.bitrate, &stream.ext, &stream.level);
            if !quality_at_least(actual, requested) {
                continue;
            }
            store_cached_download(&key, &stream.url, &stream.ext);
            return Ok(ResolvedLink {
                url: stream.url,
                ext: stream.ext,
                bitrate: 0,
                level: quality.to_owned(),
                expires_at,
            });
        }
    }
    if !plan.allow_fallback {
        return Err(AppError::new(
            ErrorCode::Other,
            format!(
                "netease audio quality {} is unavailable for this song or account",
                plan.levels.join(",")
            ),
        ));
    }
    let url = resolve_weapi_fallback(id, &plan.levels, cookie, transport, timeout)?;
    store_cached_download(&key, &url, "");
    Ok(ResolvedLink {
        url,
        ext: String::new(),
        bitrate: 0,
        level: quality.to_owned(),
        expires_at,
    })
}

fn resolve_at<T: ResolveTransport>(
    id: &str,
    quality: &str,
    cookie_text: &str,
    transport: &T,
    timeout: Duration,
    now_secs: i64,
) -> Result<ResolvedLink, AppError> {
    let normalized_cookie = normalize_netease_cookie(cookie_text);
    resolve_inner(
        id,
        quality,
        &normalized_cookie,
        transport,
        timeout,
        now_secs,
    )
    .map_err(|err| sanitize_error(err, cookie_text, &normalized_cookie))
}

/// 走可注入传输层的网易云取链；默认单测走假实现，不联网。
pub fn resolve_with_transport<T: ResolveTransport>(
    id: &str,
    quality: &str,
    cookie_text: &str,
    transport: &T,
    timeout: Duration,
) -> Result<ResolvedLink, AppError> {
    resolve_at(
        id,
        quality,
        cookie_text,
        transport,
        timeout,
        unix_now_secs(),
    )
}

fn resolve_cookie_path(cookie_file: Option<&Path>) -> Option<PathBuf> {
    cookie_file
        .map(Path::to_path_buf)
        .or_else(super::tools::netease_cookie_path)
}

/// 只读网易独立 Cookie：显式路径优先，否则程序目录 netease_cookie.txt；
/// 读取与回落环境变量口径复用 netease_search::load_cookie_text，绝不指向 B站 cookies.txt。
pub fn load_netease_cookie_text(cookie_file: Option<&Path>) -> String {
    let path = resolve_cookie_path(cookie_file);
    load_cookie_text(path.as_deref())
}

/// 联网入口：读取网易独立 Cookie，走真实 ureq 传输层。
pub fn resolve_netease(
    id: &str,
    quality: &str,
    cookie_file: Option<&Path>,
) -> Result<ResolvedLink, AppError> {
    let cookie_text = load_netease_cookie_text(cookie_file);
    resolve_with_transport(
        id,
        quality,
        &cookie_text,
        &UreqResolveTransport,
        REQUEST_TIMEOUT,
    )
}

/// 对齐 Go main.go exitCodeFor：错误文本含 quality+(unavailable|unsupported) → 4；
/// 含 -460 / vip / login / copyright → 5；其余 3。空 id 在 Go 是参数错（failUsage）→ 2。
pub fn go_exit_code_for(message: &str) -> i32 {
    if message == USAGE_EMPTY_ID_MESSAGE {
        return EXIT_USAGE;
    }
    let lower = message.to_lowercase();
    if lower.contains("quality") && (lower.contains("unavailable") || lower.contains("unsupported"))
    {
        return 4;
    }
    if lower.contains("-460")
        || lower.contains("vip")
        || lower.contains("login")
        || lower.contains("copyright")
    {
        return 5;
    }
    3
}

/// 已接入 SourceRouter / AppState 的网易直链解析器。
#[derive(Debug, Clone, Default)]
pub struct NeteaseLinkResolver {
    pub cookie_file: Option<PathBuf>,
}

impl LinkResolver for NeteaseLinkResolver {
    fn resolve_link(&self, id: &str, quality: Option<&str>) -> Result<ResolvedLink, AppError> {
        resolve_netease(id, quality.unwrap_or("auto"), self.cookie_file.as_deref())
    }

    /// 内置版此前缺失的在线歌词能力：走本仓纯 Rust `/weapi/song/lyric` 实现，
    /// 不再静默返回 Ok(None)。无歌词时仍如实返回 Ok(None)。
    fn lyrics(&self, id: &str) -> Result<Option<String>, AppError> {
        super::netease_lyrics::fetch_netease_lyrics(id, self.cookie_file.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    type FakeResult = Option<Result<NeteaseHttpResponse, TransportError>>;
    type CapturedCall = (String, String, Vec<(String, String)>, String);

    #[derive(Default)]
    struct FakeTransport {
        get_response: FakeResult,
        post_response: FakeResult,
        weapi_response: FakeResult,
        calls: RefCell<Vec<CapturedCall>>,
    }

    impl ResolveTransport for FakeTransport {
        fn get(
            &self,
            url: &str,
            headers: &[(&'static str, String)],
            _timeout: Duration,
        ) -> Result<NeteaseHttpResponse, TransportError> {
            self.calls.borrow_mut().push((
                "GET".to_owned(),
                url.to_owned(),
                headers
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
                String::new(),
            ));
            match &self.get_response {
                Some(Ok(resp)) => Ok(resp.clone()),
                Some(Err(err)) => Err(err.clone()),
                None => Ok(NeteaseHttpResponse {
                    status: 200,
                    body: "{}".to_owned(),
                }),
            }
        }

        fn post(
            &self,
            url: &str,
            headers: &[(&'static str, String)],
            body: &str,
            _timeout: Duration,
        ) -> Result<NeteaseHttpResponse, TransportError> {
            self.calls.borrow_mut().push((
                "POST".to_owned(),
                url.to_owned(),
                headers
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
                body.to_owned(),
            ));
            let response = if url == WEAPI_DOWNLOAD_API {
                &self.weapi_response
            } else {
                &self.post_response
            };
            match response {
                Some(Ok(resp)) => Ok(resp.clone()),
                Some(Err(err)) => Err(err.clone()),
                None => Ok(NeteaseHttpResponse {
                    status: 200,
                    body: "{}".to_owned(),
                }),
            }
        }
    }

    fn ok(body: &str) -> FakeResult {
        Some(Ok(NeteaseHttpResponse {
            status: 200,
            body: body.to_owned(),
        }))
    }

    fn status(status: u16) -> FakeResult {
        Some(Ok(NeteaseHttpResponse {
            status,
            body: String::new(),
        }))
    }

    fn stream_body(url: &str, audio_type: &str, encode_type: &str, br: i64, level: &str) -> String {
        serde_json::json!({
            "data": [{
                "url": url,
                "code": 200,
                "type": audio_type,
                "br": br,
                "level": level,
                "encodeType": encode_type
            }]
        })
        .to_string()
    }

    fn header_map<'a, T: AsRef<str> + 'a>(headers: &'a [(T, String)]) -> BTreeMap<&'a str, &'a str> {
        headers
            .iter()
            .map(|(k, v)| (k.as_ref(), v.as_str()))
            .collect()
    }

    fn next_song_id() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(8_100_000_000);
        NEXT.fetch_add(1, Ordering::Relaxed).to_string()
    }

    const NOW: i64 = 1_700_000_000;

    // Go netease/download_fallback_test.go 的响应向量（TestPublicDownloadURLParsesPlayerURLV1）。
    const GO_PUBLIC_EXHIGH_BODY: &str = r#"{"data":[{"url":"https://cdn.example/song.mp3","code":200,"type":"mp3","br":320004,"level":"exhigh","encodeType":"mp3"}]}"#;
    const GO_EAPI_EXHIGH_BODY: &str = r#"{"data":[{"url":"https://cdn.example/eapi.mp3","code":200,"type":"mp3","br":320004,"level":"exhigh"}]}"#;

    // Go EncryptEApi(netease.DownloadEAPI, payload) 离线生成：netEase-cli 现文 + Go 1.27.5。
    const GO_EAPI_EXHIGH_PAYLOAD: &str = r#"{"encodeType":"flac","header":"{\"os\":\"pc\",\"appver\":\"8.9.70\",\"osver\":\"\",\"deviceId\":\"pyncm!\",\"requestId\":\"12345678\"}","ids":[3416268491],"level":"exhigh"}"#;
    const GO_EAPI_EXHIGH_PARAMS: &str = "fa90b329e9614f79e79598f37dc2edb487f00d1bc4c9b24cd57e6c318b9073567565d994ef3a89f5356c243f90d8099d485db260fa577059c3e1cfbfb3b6e9c157e2dbb5c19220c20ee55de2b6b8e0c0da6346d00362771113455a98a163207cd9f53e12a97f2720d086f85d32ad2a28193c156941cee94d17deb2a61ae30cd5975e1abb7907851a954b9b8413d28aeaa1a2bba83665f54a6a895a19192b6b01fc5b4f07d571eab714cd6c184d26b531eb5adc6ec3bafbf139529a968a341539f05094720c89b4ef30fc898313da073b7c8e643e149384e4c350b4297c7189ef0b31dc122e7acd03cbd529344d0b2365ead3da9ca0cf2b00d44c1d812146ec036ed392ccaa2396ea7bbde87535728ac6";
    const GO_EAPI_VIVID_PAYLOAD: &str = r#"{"encodeType":"mp3","header":"{\"os\":\"android\",\"appver\":\"9.5.61\",\"osver\":\"\",\"deviceId\":\"pyncm!\",\"requestId\":\"12345678\"}","ids":[987654321],"level":"vivid"}"#;
    const GO_EAPI_VIVID_PARAMS: &str = "fa90b329e9614f79e79598f37dc2edb487f00d1bc4c9b24cd57e6c318b9073567565d994ef3a89f5356c243f90d8099d92e23ee7179cf1483f5d6fdb2a2273834c54cef774ada8b963360fccf34a6a86e41d6869c8045eb60cca73ff269460141ae0c6b659c60cfe61a49112fd8f41cef8e5bf1c43221099e9f52ca5b7cc033cec9d2ff76c9200ebee36ee7a432da373c82aadc7120b89928684547eb76ba425d061505a4f7eddf5c48a70af9e8de566925681c1009adad86f92ab45f2945d0250a8e1442f202f237bdbf77b0a76d146c07e7d448200ba88ee065f82ccd1854b834c376d1d7a27086265a8bf19b52f461b7cd58c7f797027f16c3782e6c0133f3e32996f81deb45c2f440a71a80a541d";

    // Go 现文无 WeAPI 回退现成向量：按 crypto.go:140 现文算法 + netease_search.rs:1012-1020
    // 固定 secKey 离线确定性生成（不联网）；WEAPI 响应结构取 Go download.go:131-137。
    const GO_WEAPI_SEC_KEY: &str = "0123456789ABCDEF";
    const GO_WEAPI_EXHIGH_PAYLOAD: &str = r#"{"br":320000,"ids":["3416268491"]}"#;
    const GO_WEAPI_EXHIGH_PARAMS: &str = "X3qAq/ky2uIhSrlaodL2GGPRSondW6gGghe8c6dUgSFzbh5+WWEDtu+/I71d5ck+o8UGGu8BbwweEb5RZlw8ZLX6ZRjmPXdm7GGsnnniSsU=";
    const GO_WEAPI_STANDARD_PAYLOAD: &str = r#"{"br":128000,"ids":["3416268491"]}"#;
    const GO_WEAPI_STANDARD_PARAMS: &str = "JCOAJj+hyHPuu61iHGYJWHaik3AXAFh8IungyPEsgWaU4gvkKte7rAjrHpUtd0XxaPIHirPNEFyj22WTfBwOanNgzVyiGXVGSSD2BKkPUGI=";
    const GO_WEAPI_ENC_SEC_KEY: &str = "76b7934417bc7e2c67d6f91ce791b7b5e0097c20cbf92fd92e28e732c2a4a8f39f32bb5994988cc3c9d3e4e70f7976fce22c6de0a6fa903eb7198c5ae8da9c11d1da84e1792ebe1ea7fce9ee7c6d6a6e6cb9aae484a023a0c5c46842d8d96d6601156201a48f8bbbf51e4ec34e598de36bb70a80be3a6a223751a8c27b749269";
    const GO_WEAPI_FALLBACK_BODY: &str = r#"{"data":[{"url":"https://cdn.example/weapi.mp3","code":200,"br":320000}]}"#;

    #[test]
    fn go_public_vector_maps_url_ext_bitrate_level() {
        let stream = parse_download_json(GO_PUBLIC_EXHIGH_BODY, DownloadStage::Public, Some("exhigh"))
            .expect("go vector");
        assert_eq!(stream.url, "https://cdn.example/song.mp3");
        assert_eq!(stream.ext, "mp3");
        assert_eq!(stream.bitrate, 320004);
        assert_eq!(stream.level, "exhigh");

        let eapi = parse_download_json(GO_EAPI_EXHIGH_BODY, DownloadStage::Eapi, None).expect("go eapi");
        assert_eq!(eapi.url, "https://cdn.example/eapi.mp3");
        assert_eq!(eapi.ext, "mp3");
        assert_eq!(eapi.bitrate, 320004);
        assert_eq!(eapi.level, "exhigh");

        // public：响应 level 为空回落请求档位；type 优先于 encodeType；首尾空白与大小写归一。
        let fallback = parse_download_json(
            r#"{"data":[{"url":"https://cdn/x","type":" MP3 ","br":320004,"encodeType":"flac"}]}"#,
            DownloadStage::Public,
            Some(" EXHIGH "),
        )
        .expect("fallback level");
        assert_eq!(fallback.ext, "mp3");
        assert_eq!(fallback.level, "exhigh");
        assert_eq!(fallback.url, "https://cdn/x");

        // type 为空时取 encodeType。
        let from_encode_type = parse_download_json(
            r#"{"data":[{"url":"https://cdn/y","type":"  ","encodeType":"flac","br":999000,"level":" LOSSLESS "}]}"#,
            DownloadStage::Public,
            Some("lossless"),
        )
        .expect("encodeType");
        assert_eq!(from_encode_type.ext, "flac");
        assert_eq!(from_encode_type.level, "lossless");
    }

    #[test]
    fn missing_empty_and_malformed_download_responses_map_to_errors() {
        for body in ["", "not json", "{", "[]", "\"x\""] {
            let err = parse_download_json(body, DownloadStage::Public, Some("exhigh"))
                .expect_err("bad public json");
            assert_eq!(err.code(), ErrorCode::Json, "body={body}");
            assert!(
                err.message().starts_with("public download json parse error: "),
                "message={}",
                err.message()
            );
            let err = parse_download_json(body, DownloadStage::Eapi, None).expect_err("bad eapi json");
            assert_eq!(err.code(), ErrorCode::Json);
            assert!(err.message().starts_with("eapi json parse error: "));
        }
        for body in [
            "{}",
            "null",
            r#"{"data":null}"#,
            r#"{"data":[]}"#,
            r#"{"data":[null]}"#,
            r#"{"data":[{"url":""}]}"#,
        ] {
            let err = parse_download_json(body, DownloadStage::Public, Some("exhigh"))
                .expect_err("missing public url");
            assert_eq!(err.code(), ErrorCode::NotFound, "body={body}");
            assert_eq!(err.message(), "public download url not found");
            let err = parse_download_json(body, DownloadStage::Eapi, None).expect_err("missing eapi url");
            assert_eq!(err.code(), ErrorCode::NotFound);
            assert_eq!(err.message(), "eapi download url not found");
        }
        // 字段类型错误按坏 JSON 处理（含 Go 会解析但下载不判定的 item.code）。
        for body in [
            r#"{"data":"x"}"#,
            r#"{"data":{}}"#,
            r#"{"data":[{"url":123}]}"#,
            r#"{"data":[{"br":"320"}]}"#,
            r#"{"data":[{"br":320000.5,"url":"u"}]}"#,
            r#"{"data":[{"code":"200","url":"u"}]}"#,
            r#"{"data":[{"level":1,"url":"u"}]}"#,
        ] {
            let err = parse_download_json(body, DownloadStage::Public, Some("exhigh"))
                .expect_err("malformed public");
            assert_eq!(err.code(), ErrorCode::Json, "body={body}");
            assert!(err.message().starts_with("public download json parse error: "));
        }
        // 缺失字段按零值；url 仅空白仍非空（Go 只判 == ""）；未知字段忽略。
        let sparse = parse_download_json(
            r#"{"data":[{"url":" ","extra":true}]}"#,
            DownloadStage::Eapi,
            None,
        )
        .expect("sparse");
        assert_eq!(sparse.url, " ");
        assert_eq!(sparse.ext, "");
        assert_eq!(sparse.bitrate, 0);
        assert_eq!(sparse.level, "");
    }

    #[test]
    fn quality_normalization_aliases_and_levels_follow_go() {
        use NormalizedQuality::*;
        let cases: &[(&str, Option<NormalizedQuality>)] = &[
            ("auto", Some(Auto)),
            ("", Some(Auto)),
            (" AUTO ", Some(Auto)),
            ("preview", Some(Preview)),
            ("sample", Some(Preview)),
            ("low", Some(Low)),
            ("64k", Some(Low)),
            ("standard", Some(Standard)),
            ("128k", Some(Standard)),
            ("m500", Some(Standard)),
            ("higher", Some(Higher)),
            ("192", Some(Higher)),
            ("medium", Some(Higher)),
            ("high", Some(High)),
            ("320k", Some(High)),
            ("m800", Some(High)),
            ("hq", Some(High)),
            ("exhigh", Some(High)),
            ("highest", Some(High)),
            ("lossless", Some(Lossless)),
            ("flac", Some(Lossless)),
            ("f000", Some(Lossless)),
            ("hires", Some(HiRes)),
            ("hi_res", Some(HiRes)),
            ("Hi-Res", Some(HiRes)),
            ("24bit", Some(HiRes)),
            ("sq", Some(HiRes)),
            ("zq24", Some(HiRes)),
            ("ultra", Some(Ultra)),
            ("640", Some(Ultra)),
            ("ogg", Some(Ultra)),
            ("spatial", Some(Spatial)),
            ("sky", Some(Spatial)),
            ("jyeffect", Some(Spatial)),
            ("vivid", Some(Vivid)),
            ("atmos", Some(Atmos)),
            ("q000", Some(Atmos)),
            ("dolby", Some(Atmos)),
            ("atmos_51", Some(Atmos51)),
            ("5.1", Some(Atmos51)),
            ("q001", Some(Atmos51)),
            ("master", Some(Master)),
            ("ai00", Some(Master)),
            ("zq32", Some(Master)),
            ("jymaster", Some(Master)),
            ("bogus", None),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_quality(input), *expected, "input={input}");
        }

        // Go netease/quality_test.go TestNeteaseLevelForQuality 的向量（取每档首个 level）。
        let go_vectors: &[(&str, &str)] = &[
            ("standard", "standard"),
            ("higher", "higher"),
            ("high", "exhigh"),
            ("320k", "exhigh"),
            ("lossless", "lossless"),
            ("hi_res", "hires"),
            ("dolby", "dolby"),
            ("spatial", "sky"),
            ("master", "jymaster"),
        ];
        for (input, first_level) in go_vectors {
            let normalized = normalize_quality(input).expect("normalized");
            let levels = levels_for_quality(normalized).expect("levels");
            assert_eq!(levels[0], *first_level, "input={input}");
        }
        assert_eq!(levels_for_quality(Spatial), Some(&["sky", "jyeffect"][..]));
        assert_eq!(levels_for_quality(Vivid), Some(&["vivid"][..]));
        assert_eq!(levels_for_quality(High), Some(&["exhigh"][..]));
        assert_eq!(levels_for_quality(Higher), Some(&["higher"][..]));
        assert_eq!(levels_for_quality(Standard), Some(&["standard"][..]));
        assert_eq!(levels_for_quality(Lossless), Some(&["lossless"][..]));
        assert_eq!(levels_for_quality(HiRes), Some(&["hires"][..]));
        assert_eq!(levels_for_quality(Atmos), Some(&["dolby"][..]));
        assert_eq!(levels_for_quality(Master), Some(&["jymaster"][..]));
        for unsupported in [Auto, Preview, Low, Ultra, Atmos51] {
            assert_eq!(levels_for_quality(unsupported), None, "unsupported={unsupported:?}");
        }
    }

    #[test]
    fn preferred_download_levels_follows_extras_rules() {
        assert_eq!(
            preferred_download_levels(None, None),
            vec!["jymaster", "sky", "jyeffect", "vivid", "dolby", "hires", "lossless", "exhigh", "higher", "standard"]
        );
        assert_eq!(
            preferred_download_levels(Some("lossless"), Some("standard")),
            vec!["lossless"]
        );
        assert_eq!(preferred_download_levels(Some("  EXHIGH "), None), vec!["exhigh"]);
        assert_eq!(preferred_download_levels(Some(""), Some("dolby")), vec!["dolby"]);
        assert_eq!(preferred_download_levels(None, Some("vivid")), vec!["vivid"]);
        assert_eq!(preferred_download_levels(Some("   "), Some(" sky ")), vec!["sky"]);
        // netease_level 非空但不可识别时不回落 level（Go 现文行为）。
        assert_eq!(
            preferred_download_levels(Some("unknown"), Some("standard")),
            AUTO_LEVELS.to_vec()
        );
        for level in AUTO_LEVELS {
            assert_eq!(preferred_download_levels(Some(level), None), vec![level]);
        }
    }

    #[test]
    fn resolve_plan_matches_go_auto_and_explicit_selection() {
        let auto = plan_for_quality("auto").expect("auto");
        assert_eq!(auto.levels, AUTO_LEVELS.to_vec());
        assert!(auto.allow_fallback);
        for raw in [" AUTO ", "", "  "] {
            let plan = plan_for_quality(raw).expect("normalized auto");
            assert_eq!(plan.levels, AUTO_LEVELS.to_vec(), "raw={raw:?}");
            assert!(plan.allow_fallback, "raw={raw:?}");
        }
        let high = plan_for_quality("320k").expect("320k");
        assert_eq!(high.levels, vec!["exhigh"]);
        assert!(!high.allow_fallback);
        let spatial = plan_for_quality("spatial").expect("spatial");
        assert_eq!(spatial.levels, vec!["sky", "jyeffect"]);
        assert!(!spatial.allow_fallback);
        let lossless = plan_for_quality("lossless").expect("lossless");
        assert_eq!(lossless.levels, vec!["lossless"]);
        assert!(!lossless.allow_fallback);
        for unsupported in ["ultra", "preview", "low", "atmos_51", "bogus"] {
            let err = plan_for_quality(unsupported).expect_err("unsupported");
            assert_eq!(err.code(), ErrorCode::Other);
            assert_eq!(err.message(), format!("unsupported netease audio quality: {unsupported}"));
            assert_eq!(go_exit_code_for(err.message()), 4);
        }
        // 原始空白/大小写保留在错误文本（Go 用未 trim 的 *quality）。
        let raw = " Bogus ";
        let err = plan_for_quality(raw).expect_err("unsupported raw");
        assert_eq!(err.message(), format!("unsupported netease audio quality: {raw}"));
    }

    #[test]
    fn audio_quality_and_rank_follow_go_vectors() {
        let go_vectors: &[(i64, &str, &str, AudioQuality)] = &[
            (320_000, "mp3", "higher", AudioQuality::Higher),
            (2_304_000, "wav", "jymaster", AudioQuality::Master),
            (900_000, "flac", "sky", AudioQuality::Spatial),
            (320_000, "mp3", "vivid", AudioQuality::Vivid),
            (900_000, "flac", "dolby", AudioQuality::Atmos),
            (900_000, "flac", "hires", AudioQuality::HiRes),
            (900_000, "flac", "lossless", AudioQuality::Lossless),
            (128_000, "mp3", "", AudioQuality::Standard),
            (1_200_000, "flac", "", AudioQuality::HiRes),
        ];
        for (br, ext, level, expected) in go_vectors {
            assert_eq!(audio_quality(*br, ext, level), *expected, "br={br} ext={ext} level={level}");
        }
        let threshold_vectors: &[(i64, &str, &str, AudioQuality)] = &[
            (2_000_000, "wav", "", AudioQuality::Master),
            (1_999_999, "wav", "", AudioQuality::HiRes),
            (1_000_000, "flac", "", AudioQuality::HiRes),
            (999_999, "flac", "", AudioQuality::Lossless),
            (1, "flac", "", AudioQuality::Lossless),
            (1, "wav", "", AudioQuality::Lossless),
            (1, "wav", "jyeffect", AudioQuality::Spatial),
            (700_000, "mp3", "", AudioQuality::Lossless),
            (699_999, "mp3", "", AudioQuality::High),
            (280_000, "mp3", "", AudioQuality::High),
            (279_999, "mp3", "", AudioQuality::Higher),
            (160_000, "mp3", "", AudioQuality::Higher),
            (159_999, "mp3", "", AudioQuality::Standard),
            (96_000, "mp3", "", AudioQuality::Standard),
            (95_999, "mp3", "", AudioQuality::Low),
            (320_000, "mp3", "unknown", AudioQuality::High),
            (320_000, "mp3", " LOSSLESS ", AudioQuality::Lossless),
        ];
        for (br, ext, level, expected) in threshold_vectors {
            assert_eq!(audio_quality(*br, ext, level), *expected, "br={br} ext={ext} level={level}");
        }
        assert!(!quality_at_least(AudioQuality::High, AudioQuality::Lossless));
        assert!(quality_at_least(AudioQuality::Lossless, AudioQuality::High));
        assert!(!quality_at_least(AudioQuality::Low, AudioQuality::Standard));
        assert!(quality_at_least(AudioQuality::Master, AudioQuality::Standard));
        assert!(quality_at_least(AudioQuality::Spatial, AudioQuality::Spatial));
        for (level, expected) in [
            ("jymaster", AudioQuality::Master),
            ("sky", AudioQuality::Spatial),
            ("jyeffect", AudioQuality::Spatial),
            ("vivid", AudioQuality::Vivid),
            ("dolby", AudioQuality::Atmos),
            ("hires", AudioQuality::HiRes),
            ("lossless", AudioQuality::Lossless),
            ("exhigh", AudioQuality::High),
            ("higher", AudioQuality::Higher),
            ("standard", AudioQuality::Standard),
        ] {
            assert_eq!(quality_for_level(level), Some(expected));
        }
        assert_eq!(quality_for_level("unknown"), None);
    }

    #[test]
    fn audio_type_normalization_and_mp3_boundary_follow_go() {
        let type_vectors: &[(&str, &str, &str)] = &[
            ("mp3", "", "mp3"),
            ("MP3", "", "mp3"),
            (" mp3 ", "", "mp3"),
            ("flac", "", "flac"),
            (".FLAC", "exhigh", "flac"),
            ("wav", "", "wav"),
            (".wav", "", "wav"),
            ("m4a", "", "m4a"),
            ("ogg", "lossless", "flac"),
            ("ogg", "hires", "flac"),
            ("ogg", "exhigh", ""),
            ("", "lossless", "flac"),
            ("", "exhigh", ""),
            ("mp3", "lossless", "mp3"),
            ("flac", "exhigh", "flac"),
            (" .flac ", "exhigh", ""),
        ];
        for (audio_type, level, expected) in type_vectors {
            assert_eq!(normalize_audio_type(audio_type, level), *expected, "type={audio_type:?} level={level}");
        }
        // Go neteasePublicEncodeType：mp3 档定死 encodeType=mp3；无损类高档请求 flac（并列登记项）。
        for level in ["standard", "higher", "exhigh", "vivid", "", "unknown", " EXHIGH "] {
            assert_eq!(public_encode_type(level), "mp3", "level={level:?}");
        }
        for level in ["lossless", "hires", "dolby", "sky", "jymaster", "jyeffect", " LOSSLESS "] {
            assert_eq!(public_encode_type(level), "flac", "level={level:?}");
        }
        // Go getEAPIDownloadURL：仅 vivid 用 Android 头 + mp3；其余（含 exhigh）encodeType=flac。
        assert_eq!(eapi_encode_and_header("vivid"), ("mp3", EAPI_ANDROID_HEADER));
        assert_eq!(eapi_encode_and_header(" VIVID "), ("mp3", EAPI_ANDROID_HEADER));
        assert!(EAPI_ANDROID_HEADER.contains(r#""os":"android""#));
        assert!(EAPI_ANDROID_HEADER.contains(r#""appver":"9.5.61""#));
        for level in ["exhigh", "standard", "higher", "lossless", "hires", "jymaster", "sky", "jyeffect", "dolby"] {
            assert_eq!(eapi_encode_and_header(level), ("flac", EAPI_PC_HEADER), "level={level}");
        }
        assert!(EAPI_PC_HEADER.contains(r#""os":"pc""#));
        assert!(EAPI_PC_HEADER.contains(r#""appver":"8.9.70""#));
        assert_eq!(first_non_empty("", "mp3"), "mp3");
        assert_eq!(first_non_empty("  ", "mp3"), "mp3");
        assert_eq!(first_non_empty("flac", "mp3"), "flac");
        assert_eq!(first_non_empty(" .flac ", "mp3"), " .flac ");
        assert_eq!(first_non_empty(" ", " "), "");
    }

    #[test]
    fn public_download_url_builds_sorted_query_and_headers() {
        assert_eq!(
            build_public_download_url("3416268491", "exhigh"),
            "https://music.163.com/api/song/enhance/player/url/v1?encodeType=mp3&ids=%5B3416268491%5D&level=exhigh"
        );
        assert_eq!(
            build_public_download_url("3416268491", "lossless"),
            "https://music.163.com/api/song/enhance/player/url/v1?encodeType=flac&ids=%5B3416268491%5D&level=lossless"
        );
        assert_eq!(query_escape("a b&c=中~-_. "), "a+b%26c%3D%E4%B8%AD~-_.+");

        let cookie = "MUSIC_U=secret; __csrf=x; os=pc; appver=8.9.70";
        let headers = public_get_headers(cookie);
        let owned_headers: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        let map = header_map(&owned_headers);
        assert_eq!(map.get("User-Agent").copied(), Some("Mozilla/5.0"));
        assert_eq!(map.get("Referer").copied(), Some("https://music.163.com/"));
        assert_eq!(map.get("Cookie").copied(), Some(cookie));
        assert!(!map.contains_key("Content-Type"));
        assert!(!map.contains_key("X-Forwarded-For"));
        let anonymous = public_get_headers("");
        assert!(!anonymous.iter().any(|(k, _)| *k == "Cookie"));

        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            ..Default::default()
        };
        let timeout = Duration::from_secs(7);
        let stream = get_public_download_url("3416268491", "exhigh", cookie, &fake, timeout)
            .expect("public stage");
        assert_eq!(stream.ext, "mp3");
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[0].1, build_public_download_url("3416268491", "exhigh"));
        let sent = header_map(&calls[0].2);
        assert_eq!(sent.get("Cookie").copied(), Some(cookie));
        assert_eq!(sent.get("User-Agent").copied(), Some("Mozilla/5.0"));
        assert_eq!(calls[0].3, "");
    }

    #[test]
    fn eapi_download_request_matches_go_reference_vectors() {
        let payload = eapi_payload_for("3416268491", "exhigh").expect("payload");
        assert_eq!(payload, GO_EAPI_EXHIGH_PAYLOAD);
        assert_eq!(encrypt_eapi(EAPI_DOWNLOAD_API, &payload), GO_EAPI_EXHIGH_PARAMS);

        let cookie = "MUSIC_U=secret; __csrf=x; os=pc; appver=8.9.70";
        let fake = FakeTransport {
            post_response: ok(GO_EAPI_EXHIGH_BODY),
            ..Default::default()
        };
        let stream = get_eapi_download_url("3416268491", "exhigh", cookie, &fake, Duration::from_secs(9))
            .expect("eapi stage");
        assert_eq!(stream.url, "https://cdn.example/eapi.mp3");
        assert_eq!(stream.ext, "mp3");
        assert_eq!(stream.bitrate, 320004);
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(calls[0].1, EAPI_DOWNLOAD_API);
        assert_eq!(calls[0].3, format!("params={GO_EAPI_EXHIGH_PARAMS}"));
        assert!(!calls[0].3.contains("secret"));
        let sent = header_map(&calls[0].2);
        assert_eq!(sent.get("User-Agent").copied(), Some(USER_AGENT));
        assert_eq!(sent.get("Referer").copied(), Some("https://music.163.com/"));
        assert_eq!(sent.get("Content-Type").copied(), Some("application/x-www-form-urlencoded"));
        assert_eq!(sent.get("Cookie").copied(), Some(cookie));
        assert_eq!(sent.get("X-Forwarded-For"), sent.get("X-Real-IP"));
        let ip = sent.get("X-Forwarded-For").copied().unwrap_or("");
        let octets: Vec<u8> = ip.split('.').filter_map(|p| p.parse::<u8>().ok()).collect();
        assert_eq!(octets.len(), 4, "ip={ip}");
        assert!(CHINA_IP_PREFIXES.iter().any(|p| p[0] == octets[0] && p[1] == octets[1]), "ip={ip}");
        assert!((1..=254).contains(&octets[2]) && (1..=254).contains(&octets[3]), "ip={ip}");
        assert!(!sent.contains_key("Content-Length"));

        let anonymous = eapi_post_headers("");
        assert!(!anonymous.iter().any(|(k, _)| *k == "Cookie"));
    }

    #[test]
    fn eapi_vivid_uses_android_header_and_mp3_encode_type() {
        let payload = eapi_payload_for("987654321", "vivid").expect("vivid payload");
        assert_eq!(payload, GO_EAPI_VIVID_PAYLOAD);
        assert_eq!(encrypt_eapi(EAPI_DOWNLOAD_API, &payload), GO_EAPI_VIVID_PARAMS);
        assert!(payload.contains(r#""encodeType":"mp3""#));
        assert!(payload.contains("android"));
        assert!(payload.contains("9.5.61"));

        let fake = FakeTransport {
            post_response: ok(&stream_body("https://cdn.example/vivid.mp3", "mp3", "mp3", 320004, "vivid")),
            ..Default::default()
        };
        let stream = get_eapi_download_url("987654321", "vivid", "", &fake, Duration::from_secs(3))
            .expect("vivid stage");
        assert_eq!(stream.ext, "mp3");
        assert_eq!(stream.level, "vivid");
        let calls = fake.calls.borrow();
        assert_eq!(calls[0].3, format!("params={GO_EAPI_VIVID_PARAMS}"));
        assert!(!calls[0].2.iter().any(|(k, _)| k == "Cookie"));
    }

    #[test]
    fn invalid_song_id_is_rejected_for_eapi_without_transport_call() {
        for bad in ["abc", "", " 123", "12x", "99999999999999999999999999"] {
            let err = eapi_payload_for(bad, "exhigh").expect_err("bad id");
            assert_eq!(err.code(), ErrorCode::Other);
            assert!(err.message().starts_with("invalid song id: "), "message={}", err.message());
        }
        assert_eq!(eapi_payload_for("+123", "exhigh").expect("plus"), GO_EAPI_EXHIGH_PAYLOAD.replace("3416268491", "123"));
        let fake = FakeTransport::default();
        let err = get_eapi_download_url("abc", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("bad id");
        assert!(err.message().starts_with("invalid song id: "));
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn public_first_then_eapi_fallback_and_quality_gate() {
        // 1) public 成功即止，不再打 EAPI。
        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            post_response: ok(GO_EAPI_EXHIGH_BODY),
            ..Default::default()
        };
        let link = resolve_at(&next_song_id(), "exhigh", "", &fake, Duration::from_secs(5), NOW).expect("public first");
        assert_eq!(link.url, "https://cdn.example/song.mp3");
        assert_eq!(link.ext, "mp3");
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");

        // 2) public 空 URL → 同档回退 EAPI。
        let fake = FakeTransport {
            get_response: ok(r#"{"data":[{"url":"","code":200}]}"#),
            post_response: ok(GO_EAPI_EXHIGH_BODY),
            ..Default::default()
        };
        let link = resolve_at(&next_song_id(), "exhigh", "", &fake, Duration::from_secs(5), NOW).expect("eapi fallback");
        assert_eq!(link.url, "https://cdn.example/eapi.mp3");
        assert_eq!(link.ext, "mp3");
        let calls = fake.calls.borrow();
        assert_eq!(calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec!["GET", "POST"]);
        assert!(calls[0].1.contains("level=exhigh"));
        assert_eq!(calls[1].1, EAPI_DOWNLOAD_API);

        // 3) 请求 lossless：public 实际 exhigh(320k mp3) 不达标 → EAPI 返回 lossless flac 才收。
        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            post_response: ok(&stream_body("https://cdn.example/eapi.flac", "flac", "flac", 999_000, "lossless")),
            ..Default::default()
        };
        let link = resolve_at(&next_song_id(), "lossless", "", &fake, Duration::from_secs(5), NOW).expect("lossless gate");
        assert_eq!(link.url, "https://cdn.example/eapi.flac");
        assert_eq!(link.ext, "flac");
        let calls = fake.calls.borrow();
        assert_eq!(calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec!["GET", "POST"]);
        assert_eq!(calls.len(), 2);

        // 4) 实际档位高于请求档位可接受（请求 exhigh，返回 lossless flac）。
        let fake = FakeTransport {
            get_response: ok(&stream_body("https://cdn.example/up.flac", "flac", "flac", 999_000, "lossless")),
            ..Default::default()
        };
        let link = resolve_at(&next_song_id(), "exhigh", "", &fake, Duration::from_secs(5), NOW).expect("higher actual accepted");
        assert_eq!(link.url, "https://cdn.example/up.flac");
        assert_eq!(link.ext, "flac");
        assert_eq!(fake.calls.borrow().len(), 1);
    }

    #[test]
    fn auto_walks_ladder_from_highest_to_lowest_and_accepts_first_sufficient() {
        let fake = FakeTransport {
            get_response: ok(&stream_body("https://cdn.example/only320.mp3", "mp3", "mp3", 320_004, "exhigh")),
            ..Default::default()
        };
        let link = resolve_at(&next_song_id(), "auto", "", &fake, Duration::from_secs(5), NOW).expect("auto ladder");
        assert_eq!(link.url, "https://cdn.example/only320.mp3");
        assert_eq!(link.ext, "mp3");
        assert_eq!(link.bitrate, 0, "Go resolveResult.bitrate 取 song.Bitrate，songFromID 未填恒为 0");
        assert_eq!(link.level, "auto");
        assert_eq!(link.expires_at, "2023-11-14T22:23:20Z");
        let calls = fake.calls.borrow();
        // jymaster..lossless 共 7 档 × (public+eapi) 全被质量闸拒绝，exhigh 档 public 接收。
        assert_eq!(calls.len(), 15);
        let expected_levels = ["jymaster", "sky", "jyeffect", "vivid", "dolby", "hires", "lossless", "exhigh"];
        for (index, level) in expected_levels.iter().enumerate() {
            assert!(calls[index * 2].1.contains(&format!("level={}", query_escape(level))), "index={index}");
            assert_eq!(calls[index * 2].0, "GET");
            if index < expected_levels.len() - 1 {
                assert_eq!(calls[index * 2 + 1].0, "POST");
                assert_eq!(calls[index * 2 + 1].1, EAPI_DOWNLOAD_API);
            }
        }
        assert!(calls[14].1.contains("encodeType=mp3&ids=") && calls[14].1.ends_with("&level=exhigh"));
    }

    #[test]
    fn explicit_quality_exhaustion_returns_go_quality_error() {
        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            post_response: ok(GO_EAPI_EXHIGH_BODY),
            ..Default::default()
        };
        let err = resolve_at(&next_song_id(), "lossless", "", &fake, Duration::from_secs(5), NOW).expect_err("lossless rejected");
        assert_eq!(err.code(), ErrorCode::Other);
        assert_eq!(err.message(), "netease audio quality lossless is unavailable for this song or account");
        assert_eq!(go_exit_code_for(err.message()), 4);
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 2, "单档 lossless：public 与 eapi 各一次，均被质量闸拒绝");
        assert_eq!(calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec!["GET", "POST"]);

        let fake = FakeTransport::default();
        let err = resolve_at(&next_song_id(), "spatial", "", &fake, Duration::from_secs(5), NOW).expect_err("spatial empty");
        assert_eq!(err.message(), "netease audio quality sky,jyeffect is unavailable for this song or account");
        assert_eq!(go_exit_code_for(err.message()), 4);
        // sky 与 jyeffect 两档 × (GET+POST) = 4 次。
        assert_eq!(fake.calls.borrow().len(), 4);

        let fake = FakeTransport::default();
        let err = resolve_at(&next_song_id(), "320k", "", &fake, Duration::from_secs(5), NOW).expect_err("alias error文本按档位");
        assert_eq!(err.message(), "netease audio quality exhigh is unavailable for this song or account");
    }

    #[test]
    fn empty_id_and_unsupported_quality_fail_before_transport() {
        let fake = FakeTransport::default();
        for id in ["", "   ", "\t\n"] {
            let err = resolve_at(id, "auto", "", &fake, Duration::from_secs(1), NOW).expect_err("empty id");
            assert_eq!(err.code(), ErrorCode::Other);
            assert_eq!(err.message(), "netease resolve usage: song id is empty");
            assert_eq!(go_exit_code_for(err.message()), 2);
        }
        for quality in ["ultra", "preview", "low", "atmos_51", "nonsense"] {
            let err = resolve_at(&next_song_id(), quality, "", &fake, Duration::from_secs(1), NOW).expect_err("bad quality");
            assert_eq!(err.message(), format!("unsupported netease audio quality: {quality}"));
            assert_eq!(go_exit_code_for(err.message()), 4);
        }
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn stage_errors_map_http_status_bad_json_timeout_and_network() {
        // 非 200（Go utils 要求严格 200，201/204 也不收）。
        for code in [301u16, 412, 500, 201, 204] {
            let fake = FakeTransport {
                get_response: status(code),
                ..Default::default()
            };
            let err = get_public_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("public status");
            assert_eq!(err.code(), ErrorCode::Other);
            assert_eq!(err.message(), format!("http request failed: status {code}"));
            let fake = FakeTransport {
                post_response: status(code),
                ..Default::default()
            };
            let err = get_eapi_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("eapi status");
            assert_eq!(err.code(), ErrorCode::Other);
            assert_eq!(err.message(), format!("http post failed: status {code}"));
        }

        // 坏 JSON：public / eapi 文本与 Go 现文一致。
        let fake = FakeTransport {
            get_response: ok("<html>bad gateway</html>"),
            ..Default::default()
        };
        let err = get_public_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("public bad json");
        assert_eq!(err.code(), ErrorCode::Json);
        assert!(err.message().starts_with("public download json parse error: "), "message={}", err.message());
        let fake = FakeTransport {
            post_response: ok("<html>bad gateway</html>"),
            ..Default::default()
        };
        let err = get_eapi_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("eapi bad json");
        assert_eq!(err.code(), ErrorCode::Json);
        assert!(err.message().starts_with("eapi json parse error: "), "message={}", err.message());

        // 无 URL（含 API 非 0 但无 data）。
        let fake = FakeTransport {
            get_response: ok(r#"{"code":-460,"message":"需要登录","data":[]}"#),
            ..Default::default()
        };
        let err = get_public_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("api nonzero no data");
        assert_eq!(err.code(), ErrorCode::NotFound);
        assert_eq!(err.message(), "public download url not found");
        let fake = FakeTransport {
            post_response: ok(r#"{"code":-460,"message":"需要登录"}"#),
            ..Default::default()
        };
        let err = get_eapi_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("eapi api nonzero");
        assert_eq!(err.message(), "eapi download url not found");
        // Go 现文对 data[0].code 只解析不判定：带 URL 时即使 code=-460 也按成功流解析。
        let item_code_body = r#"{"data":[{"url":"https://cdn.example/ok.mp3","code":-460,"type":"mp3","br":320004,"level":"exhigh"}]}"#;
        let stream = parse_download_json(item_code_body, DownloadStage::Public, Some("exhigh")).expect("item code ignored");
        assert_eq!(stream.url, "https://cdn.example/ok.mp3");

        // 超时 / 网络失败，且 Cookie 赋值遮罩。
        let fake = FakeTransport {
            get_response: Some(Err(TransportError::Timeout(
                "operation timed out; Cookie: MUSIC_U=secretvalue".to_owned(),
            ))),
            ..Default::default()
        };
        let err = get_public_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("timeout");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(err.message().starts_with("public download request timed out: "), "message={}", err.message());
        assert!(err.message().contains("Cookie: ***"));
        assert!(!err.message().contains("secretvalue"));
        let fake = FakeTransport {
            post_response: Some(Err(TransportError::Network(
                "connection refused; Cookie: MUSIC_U=secret2".to_owned(),
            ))),
            ..Default::default()
        };
        let err = get_eapi_download_url("1", "exhigh", "", &fake, Duration::from_secs(1)).expect_err("network");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(err.message().starts_with("eapi download request failed: "), "message={}", err.message());
        assert!(err.message().contains("Cookie: ***"));
        assert!(!err.message().contains("secret2"));
    }

    #[test]
    fn ureq_transport_classifies_timeout_versus_network() {
        match classify_transport_detail("request failed: timed out reading response") {
            TransportError::Timeout(detail) => assert_eq!(detail, "request failed: timed out reading response"),
            other => panic!("expected timeout, got {other:?}"),
        }
        match classify_transport_detail("connection reset by peer") {
            TransportError::Network(detail) => assert_eq!(detail, "connection reset by peer"),
            other => panic!("expected network, got {other:?}"),
        }
        match classify_transport_detail("x; Cookie: MUSIC_U=abc") {
            TransportError::Network(detail) => assert_eq!(detail, "x; Cookie: ***"),
            other => panic!("expected network, got {other:?}"),
        }
    }

    #[test]
    fn errors_are_masked_and_never_carry_cookie_secrets() {
        let raw_cookie = " MUSIC_U=rawsecretvalue; __csrf=csrf \n";
        let normalized = normalize_netease_cookie(raw_cookie);
        assert_eq!(normalized, "MUSIC_U=rawsecretvalue; __csrf=csrf; os=pc; appver=8.9.70");
        let stage_error = AppError::new(
            ErrorCode::Other,
            format!("dial failed for {normalized}; echo rawsecretvalue; Cookie: MUSIC_U=other"),
        );
        let masked = sanitize_error(stage_error, raw_cookie, &normalized);
        assert!(!masked.message().contains("rawsecretvalue"), "message={}", masked.message());
        assert!(!masked.message().contains("other"), "message={}", masked.message());
        assert!(masked.message().contains("Cookie: ***"));
        assert_eq!(masked.code(), ErrorCode::Other);

        // 走完整 resolve：传输错误细节里带 Cookie 原文，最终返回不得含凭据。
        let fake = FakeTransport {
            get_response: Some(Err(TransportError::Network(format!(
                "dial failed rawsecretvalue Cookie: {normalized}"
            )))),
            post_response: Some(Err(TransportError::Timeout(format!(
                "timeout rawsecretvalue Cookie: {normalized}"
            )))),
            ..Default::default()
        };
        let err = resolve_at(&next_song_id(), "exhigh", raw_cookie, &fake, Duration::from_secs(1), NOW).expect_err("exhausted");
        let text = format!("{} {}", err.message(), err);
        assert!(!text.contains("rawsecretvalue") && !text.contains("MUSIC_U"), "text={text}");
        assert!(!text.contains("appver=8.9.70"), "text={text}");

        // 成功返回与请求 URL 也不携带凭据（Cookie 只进 Cookie 头）。
        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            ..Default::default()
        };
        let link = resolve_at(&next_song_id(), "exhigh", raw_cookie, &fake, Duration::from_secs(1), NOW).expect("ok");
        for field in [&link.url, &link.ext, &link.level, &link.expires_at] {
            assert!(!field.contains("rawsecretvalue") && !field.contains("csrf"), "field={field}");
        }
        let calls = fake.calls.borrow();
        assert!(!calls[0].1.contains("rawsecretvalue") && !calls[0].1.contains("csrf"));
        let sent = header_map(&calls[0].2);
        assert_eq!(sent.get("Cookie").copied(), Some(normalized.as_str()));
        // 匿名请求不带 Cookie 头，也不伪造已登录客户端。
        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            ..Default::default()
        };
        let _ = resolve_at(&next_song_id(), "exhigh", "  ", &fake, Duration::from_secs(1), NOW).expect("anonymous");
        assert!(!fake.calls.borrow()[0].2.iter().any(|(k, _)| k == "Cookie"));
    }

    #[test]
    fn auto_exhausted_weapi_fallback_matches_go_vector() {
        assert_eq!(weapi_payload_for("3416268491", 320_000), GO_WEAPI_EXHIGH_PAYLOAD);
        assert_eq!(weapi_payload_for("3416268491", 128_000), GO_WEAPI_STANDARD_PAYLOAD);
        assert_eq!(
            weapi_params_with_key(GO_WEAPI_EXHIGH_PAYLOAD, GO_WEAPI_SEC_KEY).unwrap(),
            GO_WEAPI_EXHIGH_PARAMS
        );
        assert_eq!(
            weapi_params_with_key(GO_WEAPI_STANDARD_PAYLOAD, GO_WEAPI_SEC_KEY).unwrap(),
            GO_WEAPI_STANDARD_PARAMS
        );
        assert_eq!(rsa_encrypt_secret(GO_WEAPI_SEC_KEY), GO_WEAPI_ENC_SEC_KEY);
        assert_eq!(weapi_fallback_br(&["standard"]), (128_000, 128_000));
        assert_eq!(weapi_fallback_br(&["higher"]), (192_000, 192_000));
        assert_eq!(weapi_fallback_br(&["exhigh"]), (320_000, 320_000));
        assert_eq!(weapi_fallback_br(&AUTO_LEVELS), (320_000, 0));

        let fake = FakeTransport {
            weapi_response: ok(GO_WEAPI_FALLBACK_BODY),
            ..Default::default()
        };
        let link = resolve_at("3416268491", "auto", "", &fake, Duration::from_secs(1), NOW)
            .expect("weapi fallback");
        // 按 Go download.go / main.go 现文：回退成功仅给 URL，ext 空、bitrate 0、level 原样回显。
        assert_eq!(link.url, "https://cdn.example/weapi.mp3");
        assert_eq!(link.ext, "");
        assert_eq!(link.bitrate, 0);
        assert_eq!(link.level, "auto");
        assert_eq!(link.expires_at, format_rfc3339_utc(NOW + EXPIRES_TTL_SECS));

        let calls = fake.calls.borrow();
        // 10 档 × (public GET + eapi POST) 耗尽后到达 Go 的 WeAPI 回退点并发第 21 次 POST。
        assert_eq!(calls.len(), 21);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[1].0, "POST");
        assert!(calls[18].1.ends_with("&level=standard"));
        assert!(calls[19].3.starts_with("params="));
        let weapi = &calls[20];
        assert_eq!(weapi.0, "POST");
        assert_eq!(weapi.1, WEAPI_DOWNLOAD_API);
        let headers = header_map(&weapi.2);
        assert_eq!(headers.get("Referer").copied(), Some(REFERER));
        assert_eq!(
            headers.get("Content-Type").copied(),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(headers.get("User-Agent").copied(), Some(USER_AGENT));
        assert!(headers.contains_key("X-Forwarded-For"));
        assert!(headers.contains_key("X-Real-IP"));
        let (enc, params) = weapi.3.split_once('&').expect("form order");
        assert!(enc.starts_with("encSecKey="), "body={}", weapi.3);
        assert!(params.starts_with("params="), "body={}", weapi.3);
        assert_eq!(enc.len(), "encSecKey=".len() + 256);
        assert!(params.len() > "params=".len());
    }

    #[test]
    fn weapi_fallback_does_not_fabricate_success_on_empty_url_or_br_mismatch() {
        let fake = FakeTransport {
            weapi_response: ok(r#"{"data":[{"url":"","code":-460}]}"#),
            ..Default::default()
        };
        let err = resolve_at("3416268491", "auto", "", &fake, Duration::from_secs(1), NOW)
            .expect_err("empty url");
        assert_eq!(err.code(), ErrorCode::NotFound);
        assert_eq!(err.message(), WEAPI_NO_URL_MESSAGE);
        assert_eq!(go_exit_code_for(err.message()), 5);
        assert_eq!(fake.calls.borrow().len(), 21);

        let mismatch = parse_weapi_download_json(
            r#"{"data":[{"url":"https://cdn.example/song.mp3","code":200,"br":320000}]}"#,
            128_000,
        )
        .expect_err("br mismatch");
        assert_eq!(mismatch.code(), ErrorCode::Other);
        assert_eq!(
            mismatch.message(),
            "netease returned 320000 bps instead of requested 128000 bps"
        );
        assert_eq!(go_exit_code_for(mismatch.message()), 3);

        let bad_json = parse_weapi_download_json("<html>bad gateway</html>", 0).expect_err("bad json");
        assert_eq!(bad_json.code(), ErrorCode::Json);
        assert!(bad_json.message().starts_with("json parse error: "));

        let status_500 = FakeTransport {
            weapi_response: status(500),
            ..Default::default()
        };
        let err = resolve_at(&next_song_id(), "auto", "", &status_500, Duration::from_secs(1), NOW)
            .expect_err("status 500");
        assert_eq!(err.message(), "http post failed: status 500");
        assert_eq!(go_exit_code_for(err.message()), 3);
    }

    #[test]
    fn resolved_link_fields_follow_go_resolve_result() {
        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            ..Default::default()
        };
        // quality="auto"：跑完高档拒绝后最终在 exhigh 收下；level 原样回显 "auto"。
        let link = resolve_at(&next_song_id(), "auto", "", &fake, Duration::from_secs(1), NOW).expect("auto link");
        assert_eq!(link.url, "https://cdn.example/song.mp3");
        assert_eq!(link.ext, "mp3");
        assert_eq!(link.bitrate, 0);
        assert_eq!(link.level, "auto");
        assert_eq!(link.expires_at, "2023-11-14T22:23:20Z");

        // 别名 320K：归一后只请求 exhigh；结果 level 回显原始入参（不归一）。
        let link = resolve_at(&next_song_id(), "320K", "", &fake, Duration::from_secs(1), NOW + 65).expect("alias link");
        assert_eq!(link.level, "320K");
        assert_eq!(link.ext, "mp3");
        assert_eq!(link.bitrate, 0);
        assert_eq!(link.expires_at, "2023-11-14T22:24:25Z");

        // 空串 quality：Go 归一为 auto（可回退），结果 level 仍为空串。
        let link = resolve_at(&next_song_id(), "", "", &fake, Duration::from_secs(1), NOW).expect("empty quality auto plan");
        assert_eq!(link.level, "");
        assert_eq!(link.url, "https://cdn.example/song.mp3");

        // LinkResolver 默认入参 None ↔ Go --quality 默认 auto。
        assert_eq!(NeteaseLinkResolver::default().cookie_file, None);
    }

    #[test]
    fn cache_returns_first_url_for_same_song_levels_and_cookie() {
        let id = next_song_id();
        let fake1 = FakeTransport {
            get_response: ok(&stream_body("https://cdn.example/first.mp3", "mp3", "mp3", 320_004, "exhigh")),
            ..Default::default()
        };
        let first = resolve_at(&id, "exhigh", "", &fake1, Duration::from_secs(1), NOW).expect("first");
        assert_eq!(first.url, "https://cdn.example/first.mp3");
        assert_eq!(fake1.calls.borrow().len(), 1);

        // 同歌、同 level 集、同 Cookie：命中缓存，不再发请求。
        let fake2 = FakeTransport {
            get_response: ok(&stream_body("https://cdn.example/second.mp3", "mp3", "mp3", 320_004, "exhigh")),
            ..Default::default()
        };
        let second = resolve_at(&id, "exhigh", "", &fake2, Duration::from_secs(1), NOW + 600).expect("cached");
        assert_eq!(second.url, "https://cdn.example/first.mp3");
        assert_eq!(second.ext, "mp3");
        assert_eq!(second.bitrate, 0);
        assert_eq!(second.expires_at, "2023-11-14T22:33:20Z", "Go 缓存命中仍按当前时间重算 expires_at");
        assert!(fake2.calls.borrow().is_empty());

        // 别名 320k 与 exhigh 的 levels 集同为 ["exhigh"]，Go 缓存键一致 → 仍命中。
        let third = resolve_at(&id, "320k", "", &fake2, Duration::from_secs(1), NOW).expect("alias cached");
        assert_eq!(third.url, "https://cdn.example/first.mp3");
        assert_eq!(third.level, "320k");
        assert!(fake2.calls.borrow().is_empty());

        // 换 Cookie（归一后不同）→ 缓存键不同，重新取链。
        let fourth = resolve_at(&id, "exhigh", "MUSIC_U=another", &fake2, Duration::from_secs(1), NOW).expect("other cookie");
        assert_eq!(fourth.url, "https://cdn.example/second.mp3");
        assert_eq!(fake2.calls.borrow().len(), 1);
        let calls = fake2.calls.borrow();
        let sent = header_map(&calls[0].2);
        assert_eq!(sent.get("Cookie").copied(), Some("MUSIC_U=another; os=pc; appver=8.9.70"));
    }

    #[test]
    fn cookie_isolation_reads_only_netease_cookie_file() {
        let dir = std::env::temp_dir().join(format!("sg_netease_resolve_cookie_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let ne_path = dir.join(NETEASE_COOKIE_FILE_NAME);
        let bili_path = dir.join("cookies.txt");
        std::fs::write(&ne_path, " MUSIC_U=netease-secret; __csrf=csrf \n").expect("write ne");
        std::fs::write(
            &bili_path,
            ".bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tbili-secret\n",
        )
        .expect("write bili");

        assert_eq!(resolve_cookie_path(Some(&ne_path)), Some(ne_path.clone()));
        let default_path = resolve_cookie_path(None).expect("program dir netease cookie path");
        assert_eq!(default_path.file_name().and_then(|n| n.to_str()), Some(NETEASE_COOKIE_FILE_NAME));
        assert_ne!(default_path.file_name().and_then(|n| n.to_str()), Some("cookies.txt"));

        let loaded = load_netease_cookie_text(Some(&ne_path));
        assert_eq!(loaded, "MUSIC_U=netease-secret; __csrf=csrf");
        assert!(!loaded.contains("SESSDATA") && !loaded.contains("bili-secret"));
        let normalized = normalize_netease_cookie(&loaded);
        assert_eq!(normalized, "MUSIC_U=netease-secret; __csrf=csrf; os=pc; appver=8.9.70");
        assert!(!normalized.contains("bili-secret"));
        let bili_text = std::fs::read_to_string(&bili_path).expect("read bili fixture");
        assert!(bili_text.contains("SESSDATA") && bili_text.contains("bili-secret"));

        // 用读到的网易 Cookie 走完整取链：请求头只带网易登录态，不混 B站 cookies.txt 内容。
        let fake = FakeTransport {
            get_response: ok(GO_PUBLIC_EXHIGH_BODY),
            ..Default::default()
        };
        let link = resolve_at(&next_song_id(), "exhigh", &loaded, &fake, Duration::from_secs(1), NOW).expect("resolve");
        assert!(!link.url.contains("netease-secret"));
        let calls = fake.calls.borrow();
        let sent = header_map(&calls[0].2);
        let cookie_header = sent.get("Cookie").copied().unwrap_or("");
        assert_eq!(cookie_header, normalized);
        assert!(!cookie_header.contains("SESSDATA") && !cookie_header.contains("bili-secret"));
        for value in sent.values() {
            assert!(!value.contains("SESSDATA") && !value.contains("bili-secret"));
        }
        assert!(!calls[0].1.contains("netease-secret") && !calls[0].1.contains("bili-secret"));
        drop(calls);

        let eapi_headers = eapi_post_headers(&normalized);
        let map = header_map(&eapi_headers);
        assert_eq!(map.get("Cookie").copied(), Some(normalized.as_str()));
        assert!(!map.get("Cookie").copied().unwrap_or("").contains("SESSDATA"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_key_redacts_cookie_and_separates_login_scopes() {
        let secret = "MUSIC_U=secret-login-cookie; __csrf=secret-csrf";
        let key = cache_key("3416268491", &["exhigh", "lossless"], secret);
        assert!(!key.contains("MUSIC_U"));
        assert!(!key.contains("secret-login-cookie"));
        assert!(!key.contains("secret-csrf"));
        assert!(key.starts_with("3416268491:exhigh,lossless:"));
        assert_eq!(key, cache_key("3416268491", &["exhigh", "lossless"], secret));
        assert_ne!(key, cache_key("3416268491", &["exhigh", "lossless"], "MUSIC_U=other"));
        assert_ne!(key, cache_key("3416268491", &["exhigh"], secret));
    }

    #[test]
    fn download_cache_prunes_expired_and_oldest_when_full() {
        let now = Instant::now();
        let entry = |expires_at| CachedDownload {
            url: "https://cdn.example/one.mp3".to_owned(),
            ext: "mp3".to_owned(),
            expires_at,
        };
        let mut cache = HashMap::new();
        cache.insert("expired".to_owned(), entry(now));
        prune_download_cache(&mut cache, "incoming", now);
        assert!(!cache.contains_key("expired"));
        for i in 0..DOWNLOAD_CACHE_MAX {
            cache.insert(format!("old-{i}"), entry(now + Duration::from_secs(1 + i as u64)));
        }
        prune_download_cache(&mut cache, "incoming", now);
        assert_eq!(cache.len(), DOWNLOAD_CACHE_MAX - 1);
        assert!(!cache.contains_key("old-0"));
        assert!(cache.contains_key("old-1"));
        let newest = format!("old-{}", DOWNLOAD_CACHE_MAX - 1);
        prune_download_cache(&mut cache, &newest, now);
        assert!(cache.contains_key(&newest), "existing key is refreshed, not evicted");
        assert_eq!(cache.len(), DOWNLOAD_CACHE_MAX - 1);
    }

    #[test]
    fn rfc3339_utc_expiry_matches_go_format() {
        assert_eq!(format_rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_rfc3339_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_rfc3339_utc(1_700_000_600), "2023-11-14T22:23:20Z");
        assert_eq!(format_rfc3339_utc(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(format_rfc3339_utc(-1), "1969-12-31T23:59:59Z");
        assert_eq!(EXPIRES_TTL_SECS, 600);
        assert_eq!(DOWNLOAD_CACHE_TTL, Duration::from_secs(600));
        assert_eq!(PUBLIC_DOWNLOAD_API, "https://music.163.com/api/song/enhance/player/url/v1");
        assert_eq!(EAPI_DOWNLOAD_API, "https://interface3.music.163.com/eapi/song/enhance/player/url/v1");
        assert_eq!(WEAPI_DOWNLOAD_API, "http://music.163.com/weapi/song/enhance/player/url");
    }

    #[test]
    fn go_exit_code_mapping_matches_main_go() {
        assert_eq!(go_exit_code_for("netease audio quality lossless is unavailable for this song or account"), 4);
        assert_eq!(go_exit_code_for("netease audio quality sky,jyeffect is unavailable for this song or account"), 4);
        assert_eq!(go_exit_code_for("unsupported netease audio quality: ultra"), 4);
        assert_eq!(go_exit_code_for("download url not found (might be vip or copyright restricted)"), 5);
        assert_eq!(go_exit_code_for("api error -460"), 5);
        assert_eq!(go_exit_code_for("please_LOGIN first"), 5);
        assert_eq!(go_exit_code_for("netease returned 128000 bps instead of requested 320000 bps"), 3);
        assert_eq!(go_exit_code_for("http post failed: status 500"), 3);
        assert_eq!(go_exit_code_for("eapi download request failed: connection refused"), 3);
        assert_eq!(go_exit_code_for("eapi download request timed out: timed out"), 3);
        assert_eq!(go_exit_code_for(WEAPI_NO_URL_MESSAGE), 5);
        assert_eq!(go_exit_code_for(USAGE_EMPTY_ID_MESSAGE), 2);
    }
}
