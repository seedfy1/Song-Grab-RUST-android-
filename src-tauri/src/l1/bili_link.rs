//! B站直链解析：视频页/BV → view 取 cid → playurl（WBI 签名）→ 按音轨 id 挑流。
//!
//! 三段式标注只作展示，不参与扩展名判定；扩展名由实际音轨 id 决定。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;
use crate::l2::traits::{LinkResolver, ResolvedLink};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/121.0.0.0 Safari/537.36";
pub const REFERER: &str = "https://www.bilibili.com/";
pub const NAV_API: &str = "https://api.bilibili.com/x/web-interface/nav";
const VIEW_API: &str = "https://api.bilibili.com/x/web-interface/view";
const PLAYURL_API: &str = "https://api.bilibili.com/x/player/playurl";
const AUDIO_IDS: [u32; 5] = [30251, 30250, 30280, 30232, 30216];

/// 音轨 id 与扩展名的关系（扩展名由实际音轨 id 决定）。
pub fn audio_ext_for_id(id: u32) -> &'static str {
    if id == 30251 {
        "flac"
    } else {
        "m4a"
    }
}

/// 展示用三段式标注，只作展示，不当兼容承诺、不反向决定扩展名。
pub fn audio_display_label(id: u32) -> &'static str {
    match id {
        30216 => "64k-AAC-m4a",
        30232 => "132k-AAC-m4a",
        30280 => "192k-AAC-m4a",
        30250 => "杜比全景声-EC-3-m4a",
        30251 => "Hi-Res无损-FLAC-flac",
        _ => "未知音轨",
    }
}

/// 前端音质档位 → 音轨 id；None/空/auto 返回 None（按优先级挑可用）。
pub fn quality_to_audio_id(quality: Option<&str>) -> Result<Option<u32>, AppError> {
    let Some(q) = quality.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    match q.to_ascii_lowercase().as_str() {
        "auto" => Ok(None),
        "low" => Ok(Some(30216)),
        "standard" => Ok(Some(30232)),
        "high" => Ok(Some(30280)),
        "atmos" => Ok(Some(30250)),
        "hires" => Ok(Some(30251)),
        other => Err(AppError::new(
            ErrorCode::Other,
            format!("不支持的B站音质档位：{other}"),
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiliAudioTrack {
    pub id: u32,
    pub url: String,
    pub bandwidth: u32,
}

/// 从 BV 号或视频页 URL 提取 BV 号。
pub fn extract_bvid(input: &str) -> Result<String, AppError> {
    let text = input.trim();
    if text.starts_with("BV") {
        return Ok(text.to_owned());
    }
    if let Some(pos) = text.find("/video/") {
        let rest = &text[pos + "/video/".len()..];
        let bvid = rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .trim();
        if bvid.starts_with("BV") {
            return Ok(bvid.to_owned());
        }
    }
    Err(AppError::new(ErrorCode::NotFound, "无法从输入解析 BV 号"))
}

/// 解析 nav 接口里的 wbi_img 键（未登录 code=-101 仍可能带 wbi_img）。
pub fn parse_nav_wbi_keys(text: &str) -> Result<(String, String), AppError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    let data = value.get("data").and_then(|v| v.get("wbi_img")).ok_or_else(|| {
        AppError::new(ErrorCode::Other, "B站 nav 接口缺 wbi_img")
    })?;
    let img_url = data.get("img_url").and_then(|v| v.as_str()).unwrap_or("");
    let sub_url = data.get("sub_url").and_then(|v| v.as_str()).unwrap_or("");
    let img_key = url_file_stem(img_url);
    let sub_key = url_file_stem(sub_url);
    if img_key.is_empty() || sub_key.is_empty() {
        return Err(AppError::new(ErrorCode::Other, "B站 nav 接口缺 WBI 键"));
    }
    Ok((img_key, sub_key))
}

fn url_file_stem(url: &str) -> String {
    let no_query = url.split(['?', '#']).next().unwrap_or(url);
    let last = no_query.rsplit('/').next().unwrap_or(no_query);
    last.split('.').next().unwrap_or(last).to_owned()
}

/// 解析 nav 接口，判断当前登录态是否为有效大会员：
/// data.isLogin 为真，且 data.vipStatus == 1 或 data.vip.status == 1。
pub fn parse_nav_vip_status(text: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    let Some(data) = value.get("data") else {
        return false;
    };
    let login = data.get("isLogin").and_then(|v| v.as_bool()).unwrap_or(false);
    if !login {
        return false;
    }
    let vip_status = data.get("vipStatus").and_then(|v| v.as_i64()) == Some(1);
    let vip_obj_status = data
        .get("vip")
        .and_then(|v| v.get("status"))
        .and_then(|v| v.as_i64())
        == Some(1);
    vip_status || vip_obj_status
}

/// nav 接口的登录资料：isLogin / 大会员 / 用户名（uname）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BiliNavProfile {
    pub is_login: bool,
    pub is_vip: bool,
    pub uname: String,
}

/// 解析 nav 接口的登录态、大会员与用户名；未登录时用户名留空，不臆造。
pub fn parse_nav_profile(text: &str) -> BiliNavProfile {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return BiliNavProfile::default();
    };
    let Some(data) = value.get("data") else {
        return BiliNavProfile::default();
    };
    let login = data.get("isLogin").and_then(|v| v.as_bool()).unwrap_or(false);
    if !login {
        return BiliNavProfile::default();
    }
    let vip_status = data.get("vipStatus").and_then(|v| v.as_i64()) == Some(1);
    let vip_obj_status = data
        .get("vip")
        .and_then(|v| v.get("status"))
        .and_then(|v| v.as_i64())
        == Some(1);
    let uname = data
        .get("uname")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    BiliNavProfile {
        is_login: true,
        is_vip: vip_status || vip_obj_status,
        uname,
    }
}

/// 解析 view 接口，取 cid。
pub fn parse_view_cid(text: &str) -> Result<String, AppError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    let code = value.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
    if code != 0 {
        let msg = value.get("message").and_then(|v| v.as_str()).unwrap_or("未知错误");
        return Err(AppError::new(
            ErrorCode::Other,
            format!("B站 view 接口返回 code {code}：{msg}"),
        ));
    }
    let cid_value = value.get("data").and_then(|v| v.get("cid")).ok_or_else(|| {
        AppError::new(ErrorCode::NotFound, "B站 view 缺 cid")
    })?;
    let cid = match cid_value {
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.trim().to_owned(),
        _ => String::new(),
    };
    if cid.is_empty() {
        return Err(AppError::new(ErrorCode::NotFound, "B站 view 缺 cid"));
    }
    Ok(cid)
}

fn push_audio_value(value: &serde_json::Value, out: &mut Vec<BiliAudioTrack>) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                push_audio_value(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            if map.contains_key("baseUrl") || map.contains_key("base_url") {
                let id = map
                    .get("id")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
                let url = map
                    .get("baseUrl")
                    .or_else(|| map.get("base_url"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                let bandwidth = map
                    .get("bandwidth")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
                if id != 0 && !url.is_empty() {
                    out.push(BiliAudioTrack { id, url, bandwidth });
                }
            } else if let Some(audio) = map.get("audio") {
                push_audio_value(audio, out);
            }
        }
        _ => {}
    }
}

/// 解析 playurl JSON 里的全部音频音轨；接口 code 非 0 或结构缺失给出明确错误码。
pub fn parse_playurl_tracks(text: &str) -> Result<Vec<BiliAudioTrack>, AppError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    let code = value.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
    if code != 0 {
        let msg = value.get("message").and_then(|v| v.as_str()).unwrap_or("未知错误");
        return Err(AppError::new(
            ErrorCode::Other,
            format!("B站 playurl 接口返回 code {code}：{msg}"),
        ));
    }
    let dash = value.get("data").and_then(|v| v.get("dash")).ok_or_else(|| {
        AppError::new(ErrorCode::NotFound, "B站 playurl 缺 dash")
    })?;
    let mut tracks = Vec::new();
    if let Some(audio) = dash.get("audio") {
        push_audio_value(audio, &mut tracks);
    }
    if let Some(flac) = dash.get("flac").and_then(|v| v.get("audio")) {
        push_audio_value(flac, &mut tracks);
    }
    if let Some(dolby) = dash.get("dolby").and_then(|v| v.get("audio")) {
        push_audio_value(dolby, &mut tracks);
    }
    if tracks.is_empty() {
        return Err(AppError::new(ErrorCode::NotFound, "B站 playurl 未返回可用音频流"));
    }
    Ok(tracks)
}

/// 按音轨 id 挑流；显式档位不可用时返回 NotFound，不静默降档。
pub fn pick_audio_track<'a>(
    tracks: &'a [BiliAudioTrack],
    quality: Option<&str>,
) -> Result<&'a BiliAudioTrack, AppError> {
    if let Some(want) = quality_to_audio_id(quality)? {
        return tracks.iter().find(|t| t.id == want).ok_or_else(|| {
            AppError::new(ErrorCode::NotFound, format!("B站音轨 {want} 不可用"))
        });
    }
    for id in AUDIO_IDS {
        if let Some(track) = tracks.iter().find(|t| t.id == id) {
            return Ok(track);
        }
    }
    Err(AppError::new(ErrorCode::NotFound, "B站无可用音频音轨"))
}

/// 从 playurl JSON 直接挑出 ResolvedLink（纯函数，供单测与 resolve_link 共用）。
pub fn parse_playurl_link(text: &str, quality: Option<&str>) -> Result<ResolvedLink, AppError> {
    let tracks = parse_playurl_tracks(text)?;
    let track = pick_audio_track(&tracks, quality)?;
    Ok(ResolvedLink {
        url: track.url.clone(),
        ext: audio_ext_for_id(track.id).to_owned(),
        bitrate: track.bandwidth / 1000,
        level: audio_display_label(track.id).to_owned(),
        expires_at: String::new(),
    })
}

/// WBI mixin key 置换表（Bilibili 前端同一张表）。
const MIXIN_KEY_ENC_TAB: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35,
    27, 43, 5, 49, 33, 9, 42, 19, 29, 28, 14, 39, 12, 38, 41, 13,
    37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4,
    22, 25, 54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

pub fn mixin_key(img_key: &str, sub_key: &str) -> String {
    let combined = format!("{img_key}{sub_key}");
    let bytes = combined.as_bytes();
    let mut out = String::with_capacity(32);
    for &idx in &MIXIN_KEY_ENC_TAB {
        if let Some(&b) = bytes.get(idx) {
            out.push(b as char);
        }
    }
    out.truncate(32);
    out
}

fn percent_encode_component(value: &str) -> String {
    let mut out = String::new();
    for &b in value.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

/// 计算带 wts / w_rid 的查询串（参数按 key 排序后签名）。
pub fn sign_wbi_query(params: &[(&str, String)], mixin: &str, wts: u64) -> String {
    let mut pairs: Vec<(String, String)> = params
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    pairs.push(("wts".to_owned(), wts.to_string()));
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let query = pairs
        .iter()
        .map(|(k, v)| {
            let clean: String = v.chars().filter(|c| !matches!(c, '!' | '\'' | '(' | ')' | '*')).collect();
            format!("{}={}", percent_encode_component(k), percent_encode_component(&clean))
        })
        .collect::<Vec<_>>()
        .join("&");
    let w_rid = md5_hex(format!("{query}{mixin}").as_bytes());
    format!("{query}&w_rid={w_rid}")
}

const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

fn md5_hex(input: &[u8]) -> String {
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;
    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f
                .wrapping_add(a)
                .wrapping_add(MD5_K[i])
                .wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(MD5_S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut digest = Vec::with_capacity(16);
    digest.extend_from_slice(&a0.to_le_bytes());
    digest.extend_from_slice(&b0.to_le_bytes());
    digest.extend_from_slice(&c0.to_le_bytes());
    digest.extend_from_slice(&d0.to_le_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 读取 Netscape cookies.txt 里 bilibili 域的 cookie，拼成请求头（不打印值）。
pub fn bili_cookie_header_from_text(text: &str) -> String {
    let mut pairs: Vec<String> = Vec::new();
    for raw in text.lines() {
        let mut line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#HttpOnly_") {
            line = rest;
        } else if line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 7 {
            continue;
        }
        if !parts[0].to_ascii_lowercase().contains("bilibili.com") {
            continue;
        }
        let name = parts[5].trim();
        let value = parts[6].trim();
        if !name.is_empty() {
            pairs.push(format!("{name}={value}"));
        }
    }
    pairs.join("; ")
}

fn load_bili_cookie_header(cookie_file: Option<&Path>) -> String {
    let path = cookie_file
        .map(Path::to_path_buf)
        .or_else(super::tools::default_cookie_file);
    let Some(path) = path else {
        return String::new();
    };
    std::fs::read_to_string(path)
        .map(|text| bili_cookie_header_from_text(&text))
        .unwrap_or_default()
}

fn http_get_json(url: &str, cookie: &str, total_timeout: Duration) -> Result<String, AppError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .timeout(total_timeout)
        .build();
    let mut req = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Referer", REFERER)
        .set("Accept", "application/json")
        .timeout(total_timeout);
    if !cookie.is_empty() {
        req = req.set("Cookie", cookie);
    }
    let resp = req.call().map_err(|err| {
        let detail = mask_log(&err.to_string());
        AppError::new(ErrorCode::Other, format!("B站接口请求失败：{detail}"))
    })?;
    let status = resp.status();
    if !(200..300).contains(&status) {
        return Err(AppError::new(
            ErrorCode::Other,
            format!("B站接口 HTTP 状态 {status}"),
        ));
    }
    resp.into_string().map_err(|err| {
        AppError::new(
            ErrorCode::Other,
            format!("B站接口读取失败：{}", mask_log(&err.to_string())),
        )
    })
}

#[derive(Debug, Clone, Default)]
pub struct BiliLinkResolver {
    pub cookie_file: Option<PathBuf>,
}

/// 只读检测 B站 Cookie 状态：是否存在磁盘 Cookie 文件、是否登录有效、是否大会员、用户名。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BiliCookieState {
    pub has_cookie: bool,
    pub is_login: bool,
    pub is_vip: bool,
    pub uname: String,
}

/// 只读检测 B站 Cookie 状态：无 Cookie 文件直接返回空状态，不发网络请求；
/// 有 Cookie 时调 nav 接口读取 isLogin / vipStatus / uname（旧 Python 同口径）。
pub fn bili_cookie_state(cookie_file: Option<&Path>) -> Result<BiliCookieState, AppError> {
    let path = cookie_file
        .map(Path::to_path_buf)
        .or_else(super::tools::default_cookie_file);
    let Some(path) = path else {
        return Ok(BiliCookieState::default());
    };
    let text = std::fs::read_to_string(&path).map_err(|e| {
        AppError::new(ErrorCode::Io, format!("读取 B站 Cookie 文件失败：{e}"))
    })?;
    let cookie = bili_cookie_header_from_text(&text);
    if cookie.is_empty() {
        return Ok(BiliCookieState {
            has_cookie: true,
            ..Default::default()
        });
    }
    let nav_text = http_get_json(NAV_API, &cookie, Duration::from_secs(30))?;
    let profile = parse_nav_profile(&nav_text);
    Ok(BiliCookieState {
        has_cookie: true,
        is_login: profile.is_login,
        is_vip: profile.is_vip,
        uname: profile.uname,
    })
}

fn resolve_link_impl(
    cookie_file: Option<&Path>,
    id: &str,
    quality: Option<&str>,
) -> Result<ResolvedLink, AppError> {
    let bvid = extract_bvid(id)?;
    let cookie = load_bili_cookie_header(cookie_file);
    let nav_text = http_get_json(NAV_API, &cookie, Duration::from_secs(60))?;
    let (img_key, sub_key) = parse_nav_wbi_keys(&nav_text)?;
    let mixin = mixin_key(&img_key, &sub_key);
    let view_url = format!(
        "{VIEW_API}?bvid={}",
        percent_encode_component(&bvid)
    );
    let view_text = http_get_json(&view_url, &cookie, Duration::from_secs(60))?;
    let cid = parse_view_cid(&view_text)?;
    let wts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| AppError::new(ErrorCode::Other, format!("系统时间异常：{e}")))?
        .as_secs();
    let params = [
        ("bvid", bvid),
        ("cid", cid),
        ("fnval", "4048".to_owned()),
        ("qn", "127".to_owned()),
    ];
    let query = sign_wbi_query(&params, &mixin, wts);
    let play_url = format!("{PLAYURL_API}?{query}");
    let play_text = http_get_json(&play_url, &cookie, Duration::from_secs(60))?;
    parse_playurl_link(&play_text, quality)
}

impl LinkResolver for BiliLinkResolver {
    fn resolve_link(&self, id: &str, quality: Option<&str>) -> Result<ResolvedLink, AppError> {
        resolve_link_impl(self.cookie_file.as_deref(), id, quality)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::error::ErrorCode;

    const PLAYURL: &str = r#"{
        "code": 0,
        "data": {
            "dash": {
                "audio": [
                    {"id": 30216, "baseUrl": "https://cdn/64.m4s", "bandwidth": 64000},
                    {"id": 30232, "baseUrl": "https://cdn/132.m4s", "bandwidth": 132000},
                    {"id": 30280, "baseUrl": "https://cdn/192.m4s", "bandwidth": 192000}
                ],
                "flac": {"audio": {"id": 30251, "baseUrl": "https://cdn/flac.m4s", "bandwidth": 1484000}},
                "dolby": {"audio": {"id": 30250, "baseUrl": "https://cdn/dolby.m4s", "bandwidth": 1665000}}
            }
        }
    }"#;

    #[test]
    fn quality_maps_to_audio_ids() {
        assert_eq!(quality_to_audio_id(Some("low")).expect("ok"), Some(30216));
        assert_eq!(quality_to_audio_id(Some("standard")).expect("ok"), Some(30232));
        assert_eq!(quality_to_audio_id(Some("high")).expect("ok"), Some(30280));
        assert_eq!(quality_to_audio_id(Some("atmos")).expect("ok"), Some(30250));
        assert_eq!(quality_to_audio_id(Some("hires")).expect("ok"), Some(30251));
        assert_eq!(quality_to_audio_id(None).expect("ok"), None);
        assert_eq!(quality_to_audio_id(Some("auto")).expect("ok"), None);
        assert_eq!(quality_to_audio_id(Some("bogus")).expect_err("err").code(), ErrorCode::Other);
    }

    #[test]
    fn display_labels_are_not_used_for_extension() {
        assert_eq!(audio_ext_for_id(30251), "flac");
        assert_eq!(audio_ext_for_id(30250), "m4a");
        assert_eq!(audio_ext_for_id(30280), "m4a");
        assert_eq!(audio_display_label(30216), "64k-AAC-m4a");
        assert_eq!(audio_display_label(30251), "Hi-Res无损-FLAC-flac");
    }

    #[test]
    fn playurl_json_parses_array_and_object_tracks() {
        let tracks = parse_playurl_tracks(PLAYURL).expect("ok");
        let ids: Vec<u32> = tracks.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![30216, 30232, 30280, 30251, 30250]);

        let hires = parse_playurl_link(PLAYURL, Some("hires")).expect("ok");
        assert_eq!(hires.ext, "flac");
        assert_eq!(hires.url, "https://cdn/flac.m4s");
        assert_eq!(hires.level, "Hi-Res无损-FLAC-flac");
        assert_eq!(hires.bitrate, 1484);

        let dolby = parse_playurl_link(PLAYURL, Some("atmos")).expect("ok");
        assert_eq!(dolby.ext, "m4a");
        assert_eq!(dolby.url, "https://cdn/dolby.m4s");
        assert_eq!(dolby.level, "杜比全景声-EC-3-m4a");

        let auto = parse_playurl_link(PLAYURL, None).expect("ok");
        assert_eq!(auto.ext, "flac", "自动档按最高可用");
    }

    #[test]
    fn playurl_errors_keep_codes() {
        assert_eq!(parse_playurl_tracks("{bad").expect_err("json").code(), ErrorCode::Json);
        let api = parse_playurl_tracks(r#"{"code":-404,"message":"啥都木有"}"#).expect_err("api");
        assert_eq!(api.code(), ErrorCode::Other);
        let empty = parse_playurl_tracks(r#"{"code":0,"data":{}}"#).expect_err("empty");
        assert_eq!(empty.code(), ErrorCode::NotFound);
        let missing = parse_playurl_link(PLAYURL, Some("hires")).expect("ok");
        assert_eq!(missing.ext, "flac");
        let json_without_hires = PLAYURL.replace("\"flac\": {\"audio\": {\"id\": 30251, \"baseUrl\": \"https://cdn/flac.m4s\", \"bandwidth\": 1484000}},", "\"flac\": {},");
        let err = parse_playurl_link(&json_without_hires, Some("hires")).expect_err("unavailable");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }

    #[test]
    fn view_cid_and_bvid_errors() {
        assert_eq!(extract_bvid("BV1xx411c7mD").expect("ok"), "BV1xx411c7mD");
        assert_eq!(
            extract_bvid("https://www.bilibili.com/video/BV1xx411c7mD/?p=1").expect("ok"),
            "BV1xx411c7mD"
        );
        assert_eq!(extract_bvid("123456").expect_err("err").code(), ErrorCode::NotFound);
        assert_eq!(parse_view_cid(r#"{"code":0,"data":{"cid":123}}"#).expect("ok"), "123");
        assert_eq!(parse_view_cid(r#"{"code":0,"data":{"cid":"456"}}"#).expect("ok"), "456");
        assert_eq!(parse_view_cid(r#"{"code":-404,"message":"x"}"#).expect_err("api").code(), ErrorCode::Other);
        assert_eq!(parse_view_cid(r#"{"code":0,"data":{}}"#).expect_err("missing").code(), ErrorCode::NotFound);
        assert_eq!(parse_view_cid("{bad").expect_err("json").code(), ErrorCode::Json);
    }

    #[test]
    fn nav_keys_and_wbi_mixin_key_and_md5_vectors() {
        let nav = r#"{"code":-101,"data":{"wbi_img":{"img_url":"https://x/7cd084941338484aae1ad9425b84077c.png","sub_url":"https://x/4932caff0ff746eab6f01bf08b70ac45.png"}}}"#;
        let (img, sub) = parse_nav_wbi_keys(nav).expect("ok");
        assert_eq!(img, "7cd084941338484aae1ad9425b84077c");
        assert_eq!(sub, "4932caff0ff746eab6f01bf08b70ac45");
        assert_eq!(mixin_key(&img, &sub), "ea1db124af3c7062474693fa704f4ff8");
        assert_eq!(parse_nav_wbi_keys("{}").expect_err("err").code(), ErrorCode::Other);
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn nav_vip_status_requires_login_and_active_vip() {
        assert!(parse_nav_vip_status(
            r#"{"code":0,"data":{"isLogin":true,"vipStatus":1,"vip":{"status":1}}}"#
        ));
        assert!(parse_nav_vip_status(
            r#"{"code":0,"data":{"isLogin":true,"vipStatus":0,"vip":{"status":1}}}"#
        ));
        assert!(!parse_nav_vip_status(
            r#"{"code":0,"data":{"isLogin":true,"vipStatus":0,"vip":{"status":0}}}"#
        ));
        assert!(!parse_nav_vip_status(
            r#"{"code":-101,"data":{"isLogin":false,"vipStatus":1}}"#
        ));
        assert!(!parse_nav_vip_status("not json"));
    }

    #[test]
    fn nav_profile_parses_uname_only_when_logged_in() {
        let p = parse_nav_profile(
            r#"{"code":0,"data":{"isLogin":true,"uname":"测试用户","vipStatus":1,"vip":{"status":1}}}"#,
        );
        assert!(p.is_login && p.is_vip);
        assert_eq!(p.uname, "测试用户");
        let anon = parse_nav_profile(r#"{"code":-101,"data":{"isLogin":false,"uname":"不该显示"}}"#);
        assert!(!anon.is_login && !anon.is_vip);
        assert!(anon.uname.is_empty(), "未登录不得输出用户名");
        assert_eq!(parse_nav_profile("not json"), BiliNavProfile::default());
    }

    #[test]
    fn wbi_query_sorts_and_appends_wrid() {
        let mixin = "ea1db124af3c7062474693fa704f4ff8";
        let params = [
            ("bvid", "BV1xx411c7mD".to_owned()),
            ("cid", "123".to_owned()),
        ];
        let query = sign_wbi_query(&params, mixin, 1702204169);
        assert!(query.starts_with("bvid=BV1xx411c7mD&cid=123&wts=1702204169&w_rid="));
        assert_eq!(query.rsplit("w_rid=").next().map(str::len), Some(32));
    }

    #[test]
    fn cookie_header_keeps_only_bilibili_domain() {
        let text = "# Netscape HTTP Cookie File\n.bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tabc\n.example.com\tTRUE\t/\tFALSE\t0\tother\tno\n#HttpOnly_.bilibili.com\tTRUE\t/\tFALSE\t0\tbili_jct\txyz\n";
        assert_eq!(bili_cookie_header_from_text(text), "SESSDATA=abc; bili_jct=xyz");
    }
}
