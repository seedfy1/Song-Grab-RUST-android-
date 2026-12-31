//! 已接线：网易云搜歌纯 Rust 实现，由 AppState 装配为 SourceResolver，替代 Go sidecar 的 search 命令。
//!
//! 对齐旧 netease-cli（Go）的 search 命令：EAPI 云搜索 POST（params=EncryptEApi）、
//! Cookie 仅网易独立口径（withClientIdentity 补 os=pc / appver=8.9.70）、随机国内 IP 头、
//! 搜索结果映射为 L0 SongDto；有 Cookie 时按 weapi 账号接口判断 VIP 过滤 privilege.fl==0。
//! 不取链、不下载、不写文件；默认单测走 FakeTransport，不联网。

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::l0::dto::{SongDto, SourceDto};
use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;
use crate::l2::dto::SongQuery;
use crate::l2::traits::SourceResolver;

pub const SEARCH_API: &str = "https://interface3.music.163.com/eapi/cloudsearch/pc";
pub const ACCOUNT_API: &str = "https://music.163.com/weapi/nuser/account/get";
pub const REFERER: &str = "https://music.163.com/";
pub const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/91.0.4472.124 Safari/537.36";
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

const NETEASE_CLIENT_OS: &str = "pc";
const NETEASE_CLIENT_APPVER: &str = "8.9.70";
const EAPI_KEY: &[u8; 16] = b"e82ckenh8dichen8";
const WEAPI_NONCE: &[u8; 16] = b"0CoJUm6Qyw8W8jud";
const WEAPI_IV: &[u8; 16] = b"0102030405060708";
const WEAPI_PUBLIC_EXPONENT: u32 = 0x010001;
const WEAPI_MODULUS_HEX: &str = "00e0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b3ab17a876aea8a5aa76d2e417629ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c4f7f0c3685b7a46bee255932575cce10b424d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ece0462db0a22b8e7";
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
pub struct NeteaseHttpResponse {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Timeout(String),
    Network(String),
}

/// 可注入传输层；真实实现走 ureq，单测用假实现不联网。
pub trait NeteaseTransport {
    fn post(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        body: &str,
        timeout: Duration,
    ) -> Result<NeteaseHttpResponse, TransportError>;
}

pub struct UreqNeteaseTransport;

impl NeteaseTransport for UreqNeteaseTransport {
    fn post(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        body: &str,
        timeout: Duration,
    ) -> Result<NeteaseHttpResponse, TransportError> {
        let agent = ureq::AgentBuilder::new().timeout(timeout).build();
        let mut req = agent.post(url);
        for (key, value) in headers {
            req = req.set(key, value.as_str());
        }
        match req.send_string(body) {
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
            Err(ureq::Error::Transport(err)) => {
                let detail = mask_log(&err.to_string());
                if detail.to_ascii_lowercase().contains("timed out")
                    || detail.to_ascii_lowercase().contains("timeout")
                {
                    Err(TransportError::Timeout(detail))
                } else {
                    Err(TransportError::Network(detail))
                }
            }
        }
    }
}

fn pseudo_random_bytes(n: usize) -> Vec<u8> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let counter = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let mut state = nanos ^ ((std::process::id() as u64) << 32) ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    if state == 0 {
        state = 0x9E37_79B9_7F4A_7C15;
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.push((state & 0xff) as u8);
    }
    out
}

fn random_string(size: usize) -> String {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    pseudo_random_bytes(size)
        .into_iter()
        .map(|b| LETTERS[(b as usize) % LETTERS.len()] as char)
        .collect()
}

fn random_china_ip() -> String {
    let bytes = pseudo_random_bytes(3);
    let prefix = CHINA_IP_PREFIXES[(bytes[0] as usize) % CHINA_IP_PREFIXES.len()];
    format!(
        "{}.{}.{}.{}",
        prefix[0],
        prefix[1],
        (bytes[1] % 254) + 1,
        (bytes[2] % 254) + 1
    )
}

/// 对齐 Go withClientIdentity：有 Cookie 时补齐 os=pc / appver=8.9.70，不覆盖已有非空值；
/// 空 Cookie 保持空，不伪装成已登录客户端。
pub fn normalize_netease_cookie(cookie: &str) -> String {
    let trimmed = cookie.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    let mut seen_os = false;
    let mut seen_appver = false;
    for raw in trimmed.split(';') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        let Some((key_raw, value_raw)) = part.split_once('=') else {
            parts.push(part.to_owned());
            continue;
        };
        let key = key_raw.trim();
        let mut value = value_raw.trim().to_owned();
        if key.eq_ignore_ascii_case("os") {
            if value.is_empty() {
                value = NETEASE_CLIENT_OS.to_owned();
            }
            seen_os = true;
        } else if key.eq_ignore_ascii_case("appver") {
            if value.is_empty() {
                value = NETEASE_CLIENT_APPVER.to_owned();
            }
            seen_appver = true;
        }
        parts.push(format!("{key}={value}"));
    }
    if !seen_os {
        parts.push(format!("os={NETEASE_CLIENT_OS}"));
    }
    if !seen_appver {
        parts.push(format!("appver={NETEASE_CLIENT_APPVER}"));
    }
    parts.join("; ")
}

/// 读网易独立 Cookie：显式路径成功即用其内容（trim 后即使空也不回落）；失败/未给路径
/// 回落环境变量 NETEASE_COOKIE。绝不读取 cookies.txt / netease_cookie.txt 之外的 B站文件。
pub fn load_cookie_text(cookie_file: Option<&Path>) -> String {
    if let Some(path) = cookie_file {
        if let Ok(text) = std::fs::read_to_string(path) {
            return text.trim().to_owned();
        }
    }
    std::env::var("NETEASE_COOKIE")
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn post_headers(normalized_cookie: &str) -> Vec<(&'static str, String)> {
    let ip = random_china_ip();
    let mut headers = vec![
        ("User-Agent", USER_AGENT.to_owned()),
        ("Referer", REFERER.to_owned()),
        ("Content-Type", "application/x-www-form-urlencoded".to_owned()),
        ("X-Forwarded-For", ip.clone()),
        ("X-Real-IP", ip),
    ];
    if !normalized_cookie.is_empty() {
        headers.push(("Cookie", normalized_cookie.to_owned()));
    }
    headers
}

fn xtime(x: u8) -> u8 {
    (x << 1) ^ if x & 0x80 != 0 { 0x1b } else { 0 }
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0u8;
    for _ in 0..8 {
        if b & 1 != 0 {
            product ^= a;
        }
        let high = a & 0x80;
        a <<= 1;
        if high != 0 {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    product
}

fn gf_inv(x: u8) -> u8 {
    if x == 0 {
        return 0;
    }
    let mut result = 1u8;
    let mut base = x;
    let mut exp = 254u32;
    while exp > 0 {
        if exp & 1 != 0 {
            result = gf_mul(result, base);
        }
        base = gf_mul(base, base);
        exp >>= 1;
    }
    result
}

fn aes_sbox(x: u8) -> u8 {
    let inv = gf_inv(x);
    inv ^ inv.rotate_left(1) ^ inv.rotate_left(2) ^ inv.rotate_left(3) ^ inv.rotate_left(4) ^ 0x63
}

fn aes128_expand_key(key: &[u8; 16]) -> [u8; 176] {
    const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];
    let mut words = [0u8; 176];
    words[..16].copy_from_slice(key);
    let mut generated = 16usize;
    let mut rcon_index = 0usize;
    while generated < 176 {
        let mut temp = [
            words[generated - 4],
            words[generated - 3],
            words[generated - 2],
            words[generated - 1],
        ];
        if generated.is_multiple_of(16) {
            temp = [
                aes_sbox(temp[1]) ^ RCON[rcon_index],
                aes_sbox(temp[2]),
                aes_sbox(temp[3]),
                aes_sbox(temp[0]),
            ];
            rcon_index += 1;
        }
        for byte in temp {
            words[generated] = words[generated - 16] ^ byte;
            generated += 1;
        }
    }
    words
}

fn aes_encrypt_block(block: &[u8; 16], round_keys: &[u8; 176]) -> [u8; 16] {
    let mut state = *block;
    for i in 0..16 {
        state[i] ^= round_keys[i];
    }
    for round in 1..=10 {
        for byte in &mut state {
            *byte = aes_sbox(*byte);
        }
        let old = state;
        for row in 0..4 {
            for col in 0..4 {
                state[col * 4 + row] = old[((col + row) % 4) * 4 + row];
            }
        }
        if round != 10 {
            for col in 0..4 {
                let i = col * 4;
                let a = [state[i], state[i + 1], state[i + 2], state[i + 3]];
                let t = a[0] ^ a[1] ^ a[2] ^ a[3];
                state[i] ^= t ^ xtime(a[0] ^ a[1]);
                state[i + 1] ^= t ^ xtime(a[1] ^ a[2]);
                state[i + 2] ^= t ^ xtime(a[2] ^ a[3]);
                state[i + 3] ^= t ^ xtime(a[3] ^ a[0]);
            }
        }
        let offset = round * 16;
        for i in 0..16 {
            state[i] ^= round_keys[offset + i];
        }
    }
    state
}

fn aes_ecb_encrypt(data: &[u8], key: &[u8; 16]) -> Vec<u8> {
    let round_keys = aes128_expand_key(key);
    let mut padded = data.to_vec();
    let pad = 16 - (padded.len() % 16);
    padded.extend(std::iter::repeat_n(pad as u8, pad));
    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.as_chunks::<16>().0 {
        out.extend_from_slice(&aes_encrypt_block(chunk, &round_keys));
    }
    out
}

fn aes_cbc_encrypt_base64(data: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> String {
    let round_keys = aes128_expand_key(key);
    let mut padded = data.to_vec();
    let pad = 16 - (padded.len() % 16);
    padded.extend(std::iter::repeat_n(pad as u8, pad));
    let mut previous = *iv;
    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.as_chunks::<16>().0 {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ previous[i];
        }
        let encrypted = aes_encrypt_block(&block, &round_keys);
        out.extend_from_slice(&encrypted);
        previous = encrypted;
    }
    base64_encode(&out)
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (1..=64)
        .map(|i| ((i as f64).sin().abs() * 4294967296.0) as u32)
        .collect();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_le_bytes());
    let mut a0 = 0x6745_2301u32;
    let mut b0 = 0xefcd_ab89u32;
    let mut c0 = 0x98ba_dcfeu32;
    let mut d0 = 0x1032_5476u32;
    for chunk in message.as_chunks::<64>().0 {
        let mut words = [0u32; 16];
        for (i, word) in words.iter_mut().enumerate() {
            *word = u32::from_le_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let mixed = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(words[g]);
            b = b.wrapping_add(mixed.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..].copy_from_slice(&d0.to_le_bytes());
    out
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn md5_hex(text: &[u8]) -> String {
    hex_lower(&md5(text))
}

fn eapi_api_path(url: &str) -> String {
    let path = if let Some(index) = url.find("://") {
        let rest = &url[index + 3..];
        match rest.find('/') {
            Some(slash) => &rest[slash..],
            None => rest,
        }
    } else {
        url
    };
    path.replace("/eapi/", "/api/")
}

/// 对齐 Go EncryptEApi：路径 /eapi/ → /api/，MD5 摘要拼数据，AES-128-ECB，PKCS7，输出小写 hex。
pub fn encrypt_eapi(url_or_path: &str, payload: &str) -> String {
    let path = eapi_api_path(url_or_path);
    let digest = md5_hex(format!("nobody{path}use{payload}md5forencrypt").as_bytes());
    let data = format!("{path}-36cd479b6b5-{payload}-36cd479b6b5-{digest}");
    hex_lower(&aes_ecb_encrypt(data.as_bytes(), EAPI_KEY))
}

fn bits_to_big(bytes_be: &[u8]) -> Vec<u32> {
    let mut limbs = Vec::new();
    let mut end = bytes_be.len();
    while end > 0 {
        let start = end.saturating_sub(4);
        let mut value = 0u32;
        for &byte in &bytes_be[start..end] {
            value = (value << 8) | byte as u32;
        }
        limbs.push(value);
        end = start;
    }
    trim_big(&mut limbs);
    limbs
}

fn trim_big(value: &mut Vec<u32>) {
    while value.len() > 1 && value.last() == Some(&0) {
        value.pop();
    }
    if value.is_empty() {
        value.push(0);
    }
}

fn cmp_big(a: &[u32], b: &[u32]) -> Ordering {
    let mut a_len = a.len();
    while a_len > 1 && a[a_len - 1] == 0 {
        a_len -= 1;
    }
    let mut b_len = b.len();
    while b_len > 1 && b[b_len - 1] == 0 {
        b_len -= 1;
    }
    if a_len != b_len {
        return a_len.cmp(&b_len);
    }
    for i in (0..a_len).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    Ordering::Equal
}

fn sub_big_assign(a: &mut Vec<u32>, b: &[u32]) {
    let mut borrow = 0i64;
    for (i, limb) in a.iter_mut().enumerate() {
        let sub = *b.get(i).unwrap_or(&0) as i64;
        let mut cur = *limb as i64 - sub - borrow;
        if cur < 0 {
            cur += 1i64 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        *limb = cur as u32;
    }
    trim_big(a);
}

fn shl1_big(value: &mut Vec<u32>) {
    let mut carry = 0u32;
    for limb in value.iter_mut() {
        let next = *limb >> 31;
        *limb = (*limb << 1) | carry;
        carry = next;
    }
    if carry != 0 {
        value.push(carry);
    }
}

fn mul_big(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = vec![0u32; a.len() + b.len() + 1];
    for (i, &ai) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &bj) in b.iter().enumerate() {
            let idx = i + j;
            let cur = out[idx] as u64 + ai as u64 * bj as u64 + carry;
            out[idx] = (cur & 0xffff_ffff) as u32;
            carry = cur >> 32;
        }
        let mut idx = i + b.len();
        while carry > 0 {
            let cur = out[idx] as u64 + carry;
            out[idx] = (cur & 0xffff_ffff) as u32;
            carry = cur >> 32;
            idx += 1;
        }
    }
    trim_big(&mut out);
    out
}

fn mod_big(value: &[u32], modulus: &[u32]) -> Vec<u32> {
    let mut rem = vec![0u32];
    for &limb in value.iter().rev() {
        for bit in (0..32).rev() {
            shl1_big(&mut rem);
            if (limb >> bit) & 1 == 1 {
                rem[0] |= 1;
            }
            if cmp_big(&rem, modulus) != Ordering::Less {
                sub_big_assign(&mut rem, modulus);
            }
        }
    }
    trim_big(&mut rem);
    rem
}

fn mul_mod_big(a: &[u32], b: &[u32], modulus: &[u32]) -> Vec<u32> {
    let product = mul_big(a, b);
    mod_big(&product, modulus)
}

fn pow_mod_big(mut base: Vec<u32>, exponent: u32, modulus: &[u32]) -> Vec<u32> {
    base = mod_big(&base, modulus);
    let mut result = vec![1u32];
    let mut exp = exponent;
    while exp > 0 {
        if exp & 1 == 1 {
            result = mul_mod_big(&result, &base, modulus);
        }
        exp >>= 1;
        if exp > 0 {
            base = mul_mod_big(&base, &base, modulus);
        }
    }
    result
}

fn big_to_hex_256(value: &[u32]) -> String {
    let mut out = String::with_capacity(256);
    for limb_index in (0..32).rev() {
        let limb = *value.get(limb_index).unwrap_or(&0);
        out.push_str(&format!("{limb:08x}"));
    }
    out
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let text = std::str::from_utf8(&pair[..]).unwrap_or("00");
            u8::from_str_radix(text, 16).unwrap_or(0)
        })
        .collect()
}

pub(crate) fn rsa_encrypt_secret(sec_key: &str) -> String {
    let reversed: String = sec_key.chars().rev().collect();
    let base = bits_to_big(reversed.as_bytes());
    let modulus = bits_to_big(&hex_bytes(WEAPI_MODULUS_HEX));
    let encrypted = pow_mod_big(base, WEAPI_PUBLIC_EXPONENT, &modulus);
    big_to_hex_256(&encrypted)
}

pub(crate) fn weapi_params_with_key(text: &str, sec_key: &str) -> Result<String, AppError> {
    // 社区口径：fallible 操作返回 Result 并用 ? 传播，不在生产代码 panic（clippy expect_used）。
    let key = <&[u8; 16]>::try_from(sec_key.as_bytes())
        .map_err(|_| AppError::new(ErrorCode::Other, "secKey 必须为 16 字节 ASCII"))?;
    let first = aes_cbc_encrypt_base64(text.as_bytes(), WEAPI_NONCE, WEAPI_IV);
    Ok(aes_cbc_encrypt_base64(first.as_bytes(), key, WEAPI_IV))
}

pub(crate) fn encrypt_weapi(text: &str) -> Result<(String, String), AppError> {
    let sec_key = random_string(16);
    let params = weapi_params_with_key(text, &sec_key)?;
    Ok((params, rsa_encrypt_secret(&sec_key)))
}

fn build_search_payload(keyword: &str) -> String {
    let quoted = serde_json::to_string(keyword).unwrap_or_else(|_| "\"\"".to_owned());
    format!(r#"{{"limit":10,"offset":0,"s":{quoted},"type":1}}"#)
}

fn parse_id(item: &Value) -> Option<String> {
    let value = item.get("id")?;
    let id = match value {
        Value::Number(num) => num.as_i64().filter(|n| *n > 0)?,
        Value::String(text) => text.trim().parse::<i64>().ok().filter(|n| *n > 0)?,
        _ => return None,
    };
    Some(id.to_string())
}

fn map_search_songs(value: &Value, is_vip: bool) -> Vec<SongDto> {
    let Some(songs) = value
        .get("result")
        .and_then(|result| result.get("songs"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in songs {
        let Some(id) = parse_id(item) else {
            continue;
        };
        let fl = item
            .get("privilege")
            .and_then(|privilege| privilege.get("fl"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if !is_vip && fl == 0 {
            continue;
        }
        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
        let artist = item
            .get("ar")
            .and_then(Value::as_array)
            .map(|artists| {
                artists
                    .iter()
                    .map(|artist| artist.get("name").and_then(Value::as_str).unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join("、")
            })
            .unwrap_or_default();
        let album = item
            .pointer("/al/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        let cover = item
            .pointer("/al/picUrl")
            .and_then(Value::as_str)
            .unwrap_or("");
        let dt_ms = item.get("dt").and_then(Value::as_i64).unwrap_or(0);
        let duration_secs = dt_ms / 1000;
        let h_size = item.pointer("/h/size").and_then(Value::as_i64).unwrap_or(0);
        let m_size = item.pointer("/m/size").and_then(Value::as_i64).unwrap_or(0);
        let l_size = item.pointer("/l/size").and_then(Value::as_i64).unwrap_or(0);
        let size = if fl >= 320000 && h_size > 0 {
            h_size
        } else if fl >= 192000 && m_size > 0 {
            m_size
        } else {
            l_size
        };
        let bitrate = if duration_secs > 0 && size > 0 {
            let value = (size.saturating_mul(8) / 1000) / duration_secs;
            u32::try_from(value.max(0)).unwrap_or(u32::MAX)
        } else {
            128
        };
        let link = format!("https://music.163.com/#/song?id={id}");
        let mut extra = Map::new();
        extra.insert("song_id".to_owned(), Value::String(id.clone()));
        out.push(SongDto {
            id: id.clone(),
            name: name.to_owned(),
            artist,
            album: album.to_owned(),
            duration: duration_secs as f64,
            size: size.max(0) as u64,
            bitrate,
            cover: cover.to_owned(),
            link,
            extra,
            source: Some(SourceDto {
                platform: "netease".to_owned(),
                canonical_url: format!("https://music.163.com/song?id={id}"),
                source_id: id,
                fetched_at: String::new(),
            }),
            play: 0,
            videos: 0,
            tags: String::new(),
            from_music: true,
        });
    }
    out
}

fn parse_search_value(text: &str) -> Result<Value, AppError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|err| AppError::new(ErrorCode::Json, format!("网易云搜索返回非 JSON：{err}")))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 200 {
        let message = value.get("message").and_then(Value::as_str).unwrap_or("");
        let detail = if message.is_empty() {
            format!("网易云搜索接口返回 code {code}")
        } else {
            format!("网易云搜索接口返回 code {code}：{message}")
        };
        return Err(AppError::new(ErrorCode::Other, detail));
    }
    Ok(value)
}

/// 纯逻辑解析：搜索 JSON + 是否 VIP；API code 必须 200，缺 id 丢弃，非 VIP 跳过 privilege.fl==0。
pub fn parse_netease_search_json(text: &str, is_vip: bool) -> Result<Vec<SongDto>, AppError> {
    let value = parse_search_value(text)?;
    Ok(map_search_songs(&value, is_vip))
}

fn map_transport_error(err: TransportError) -> AppError {
    match err {
        TransportError::Timeout(detail) => {
            AppError::new(ErrorCode::Other, format!("网易云搜索超时：{}", mask_log(&detail)))
        }
        TransportError::Network(detail) => AppError::new(
            ErrorCode::Other,
            format!("网易云搜索请求失败：{}", mask_log(&detail)),
        ),
    }
}

fn is_vip_from_account_json(text: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    let vip_type = value
        .pointer("/profile/vipType")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    code == 200 && vip_type != 0
}

fn is_vip_account<T: NeteaseTransport>(
    normalized_cookie: &str,
    transport: &T,
    timeout: Duration,
) -> bool {
    if normalized_cookie.is_empty() {
        return false;
    }
    // VIP 探测失败只当非会员，不伪造结果、不 panic。
    let (params, enc_sec_key) = match encrypt_weapi(r#"{"csrf_token":""}"#) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let body = format!("encSecKey={enc_sec_key}&params={params}");
    let headers = post_headers(normalized_cookie);
    match transport.post(ACCOUNT_API, &headers, &body, timeout) {
        Ok(resp) if (200..300).contains(&resp.status) => is_vip_from_account_json(&resp.body),
        _ => false,
    }
}

/// 走可注入传输层的网易云搜歌；先 EAPI 搜索，再在有 Cookie 时探测 VIP，失败按 Go 口径当非 VIP。
pub fn search_with_transport<T: NeteaseTransport>(
    keyword: &str,
    cookie_text: &str,
    transport: &T,
    timeout: Duration,
) -> Result<Vec<SongDto>, AppError> {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(ErrorCode::Other, "网易云搜索关键词为空"));
    }
    let cookie = normalize_netease_cookie(cookie_text);
    let payload = build_search_payload(trimmed);
    let params = encrypt_eapi(SEARCH_API, &payload);
    let body = format!("params={params}");
    let headers = post_headers(&cookie);
    let response = transport
        .post(SEARCH_API, &headers, &body, timeout)
        .map_err(map_transport_error)?;
    if !(200..300).contains(&response.status) {
        return Err(AppError::new(
            ErrorCode::Other,
            format!("网易云搜索 HTTP {}", response.status),
        ));
    }
    let value = parse_search_value(&response.body)?;
    let is_vip = is_vip_account(&cookie, transport, timeout);
    Ok(map_search_songs(&value, is_vip))
}

/// 联网入口：显式读取 netease_cookie.txt（或 NETEASE_COOKIE 回落），不碰 cookies.txt。
pub fn search_netease(keyword: &str, cookie_file: Option<&Path>) -> Result<Vec<SongDto>, AppError> {
    let cookie_text = load_cookie_text(cookie_file);
    search_with_transport(keyword, &cookie_text, &UreqNeteaseTransport, REQUEST_TIMEOUT)
}

/// 已接线的网易搜索源：把 L2 SongQuery 归一成搜索词后走本文件纯 Rust 联网入口。
/// 关键词口径对齐旧 sidecar（歌名 + 手写作者），不复制档位阶梯，不读 B站 cookies.txt。
#[derive(Debug, Clone, Default)]
pub struct NeteaseSearchResolver {
    pub cookie_file: Option<PathBuf>,
}

impl SourceResolver for NeteaseSearchResolver {
    fn resolve(&self, query: &SongQuery) -> Result<Vec<SongDto>, AppError> {
        let keyword = match query.artist.as_deref() {
            Some(artist) if !artist.trim().is_empty() => {
                format!("{} {}", query.name, artist.trim())
            }
            _ => query.name.clone(),
        };
        search_netease(&keyword, self.cookie_file.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    type FakeResult = Option<Result<NeteaseHttpResponse, TransportError>>;
    type CapturedCall = (String, Vec<(String, String)>, String);

    #[derive(Default)]
    struct FakeTransport {
        search: FakeResult,
        account: FakeResult,
        calls: RefCell<Vec<CapturedCall>>,
    }

    impl NeteaseTransport for FakeTransport {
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
            let chosen = if url == SEARCH_API { &self.search } else { &self.account };
            match chosen {
                Some(Ok(resp)) => Ok(resp.clone()),
                Some(Err(err)) => Err(err.clone()),
                None => Ok(NeteaseHttpResponse { status: 200, body: "{}".to_owned() }),
            }
        }
    }

    fn ok(body: &str) -> Option<Result<NeteaseHttpResponse, TransportError>> {
        Some(Ok(NeteaseHttpResponse { status: 200, body: body.to_owned() }))
    }

    fn header_map(headers: &[(String, String)]) -> BTreeMap<&str, &str> {
        headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
    }

    #[test]
    fn search_json_maps_fields_and_keeps_order() {
        let body = r#"{"code":200,"result":{"songCount":3,"songs":[
            {"id":1001,"name":"晴天","ar":[{"name":"周杰伦"}],"al":{"name":"叶惠美","picUrl":"http://p1"},"dt":215500,"privilege":{"fl":320000},"h":{"size":8600000},"m":{"size":4000000},"l":{"size":2000000}},
            {"id":1002,"name":"第二首","ar":[{"name":"甲"},{"name":"乙"}],"al":{"name":"专辑乙","picUrl":"http://p2"},"dt":215000,"privilege":{"fl":128000},"h":{"size":0},"m":{"size":0},"l":{"size":3440000}},
            {"id":1003,"name":"第三首","ar":[],"al":{},"dt":1000,"privilege":{"fl":128000}}
        ]}}"#;
        let songs = parse_netease_search_json(body, false).expect("parse");
        assert_eq!(songs.len(), 3);
        let first = &songs[0];
        assert_eq!(first.id, "1001");
        assert_eq!(first.name, "晴天");
        assert_eq!(first.artist, "周杰伦");
        assert_eq!(first.album, "叶惠美");
        assert_eq!(first.duration, 215.0);
        assert_eq!(first.size, 8_600_000);
        assert_eq!(first.bitrate, 320);
        assert_eq!(first.cover, "http://p1");
        assert_eq!(first.link, "https://music.163.com/#/song?id=1001");
        assert_eq!(first.extra.get("song_id").and_then(Value::as_str), Some("1001"));
        assert_eq!(first.play, 0);
        assert_eq!(first.videos, 0);
        assert_eq!(first.tags, "");
        assert!(first.from_music);
        let source = first.source.as_ref().expect("source");
        assert_eq!(source.platform, "netease");
        assert_eq!(source.source_id, "1001");
        assert_eq!(source.canonical_url, "https://music.163.com/song?id=1001");
        assert_eq!(source.fetched_at, "");
        let second = &songs[1];
        assert_eq!(second.artist, "甲、乙");
        assert_eq!(second.size, 3_440_000);
        assert_eq!(second.bitrate, 128);
        assert_eq!(second.duration, 215.0);
        let third = &songs[2];
        assert_eq!(third.album, "");
        assert_eq!(third.cover, "");
        assert_eq!(third.size, 0);
        assert_eq!(third.duration, 1.0);
        assert_eq!(third.bitrate, 128);
        assert!(songs[0].id == "1001" && songs[1].id == "1002" && songs[2].id == "1003" && third.name == "第三首" && second.name == "第二首", "响应顺序保持");
    }

    #[test]
    fn empty_result_returns_empty_without_faking() {
        assert!(parse_netease_search_json(r#"{"code":200,"result":{"songs":[]}}"#, true).expect("empty").is_empty());
        assert!(parse_netease_search_json(r#"{"code":200,"result":{}}"#, true).expect("missing").is_empty());
        assert!(parse_netease_search_json(r#"{"code":200}"#, true).expect("no result").is_empty());
    }

    #[test]
    fn missing_or_invalid_id_is_discarded() {
        let body = r#"{"code":200,"result":{"songs":[
            {"name":"缺id","privilege":{"fl":320000}},
            {"id":null,"name":"null","privilege":{"fl":320000}},
            {"id":0,"name":"zero","privilege":{"fl":320000}},
            {"id":-5,"name":"负","privilege":{"fl":320000}},
            {"id":"abc","name":"非数字","privilege":{"fl":320000}},
            {"id":2002,"name":"有效","privilege":{"fl":320000}}
        ]}}"#;
        let songs = parse_netease_search_json(body, true).expect("parse");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].id, "2002");
        assert_eq!(songs[0].name, "有效");
    }

    #[test]
    fn non_vip_filters_zero_privilege_but_vip_keeps_it() {
        let body = r#"{"code":200,"result":{"songs":[
            {"id":1,"name":"免费可播","privilege":{"fl":128000},"l":{"size":1024000},"dt":80000},
            {"id":2,"name":"VIP曲","privilege":{"fl":0},"l":{"size":2048000},"dt":80000}
        ]}}"#;
        let non_vip = parse_netease_search_json(body, false).expect("non vip");
        assert_eq!(non_vip.len(), 1);
        assert_eq!(non_vip[0].id, "1");
        let vip = parse_netease_search_json(body, true).expect("vip");
        assert_eq!(vip.len(), 2);
        assert_eq!(vip[1].id, "2");
    }

    #[test]
    fn cookie_identity_and_isolation_from_bilibili_cookie() {
        let dir = std::env::temp_dir().join(format!("sg_netease_search_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let ne_path = dir.join("netease_cookie.txt");
        let bili_path = dir.join("cookies.txt");
        std::fs::write(&ne_path, " MUSIC_U=netease-secret; __csrf=csrf \n").expect("write ne");
        std::fs::write(&bili_path, ".bilibili.com\tTRUE\t/\tFALSE\t0\tSESSDATA\tbili-secret\n").expect("write bili");
        let loaded = load_cookie_text(Some(&ne_path));
        assert_eq!(loaded, "MUSIC_U=netease-secret; __csrf=csrf");
        let normalized = normalize_netease_cookie(&loaded);
        assert_eq!(normalized, "MUSIC_U=netease-secret; __csrf=csrf; os=pc; appver=8.9.70");
        assert!(!normalized.contains("SESSDATA") && !normalized.contains("bili-secret"));
        assert!(load_cookie_text(Some(&bili_path)).contains("SESSDATA"), "显式传入别的文件只读该文件本身");
        assert_eq!(normalize_netease_cookie("MUSIC_U=a; OS=android; AppVer=9.1.20"), "MUSIC_U=a; OS=android; AppVer=9.1.20");
        assert_eq!(normalize_netease_cookie("MUSIC_U=a; os=; appver="), "MUSIC_U=a; os=pc; appver=8.9.70");
        assert_eq!(normalize_netease_cookie("  "), "");
        let headers = post_headers(&normalized);
        let map: BTreeMap<_, _> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        assert_eq!(map.get("Cookie").copied(), Some(normalized.as_str()));
        assert!(!post_headers("").iter().any(|(k, _)| *k == "Cookie"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn aes_md5_eapi_and_weapi_reference_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        let key: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let block: [u8; 16] = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff];
        let round_keys = aes128_expand_key(&key);
        assert_eq!(
            hex_lower(&aes_encrypt_block(&block, &round_keys)),
            "69c4e0d86a7b0430d8cdb78070b4c55a"
        );
        let payload = r#"{"limit":10,"offset":0,"s":"晴天","type":1}"#;
        assert_eq!(
            encrypt_eapi(SEARCH_API, payload),
            "2b5d64177aa6460fbaa3dcb1285e28954bbb4f7556e09b0fb25750f12398bb505b988b0686f3be0faeb82b73379e73c427c5a4b1ed28af5be7571363bb0fc6c1532df6d09b1295ce64c9cc7f906246b732be52d8c13f303a6164a50aa67559544d73250db162f0eed5467470158b908066f17edb11372e2e9380c28329be8c6b"
        );
        let sec_key = "0123456789ABCDEF";
        assert_eq!(
            weapi_params_with_key(r#"{"csrf_token":""}"#, sec_key).unwrap(),
            "JFVqHwmbv82oCDTxfRVJYddSPlhgTF1sNBB4JVOCCr7ELvavP8dmSXm9VWNrd/v2"
        );
        assert_eq!(
            rsa_encrypt_secret(sec_key),
            "76b7934417bc7e2c67d6f91ce791b7b5e0097c20cbf92fd92e28e732c2a4a8f39f32bb5994988cc3c9d3e4e70f7976fce22c6de0a6fa903eb7198c5ae8da9c11d1da84e1792ebe1ea7fce9ee7c6d6a6e6cb9aae484a023a0c5c46842d8d96d6601156201a48f8bbbf51e4ec34e598de36bb70a80be3a6a223751a8c27b749269"
        );
        let (params, enc) = encrypt_weapi(r#"{"csrf_token":""}"#).unwrap();
        assert!(!params.is_empty() && params.len() % 4 == 0);
        assert_eq!(enc.len(), 256);
    }

    #[test]
    fn http_status_timeout_and_network_errors_are_mapped_and_masked() {
        for status in [412u16, 500u16] {
            let fake = FakeTransport {
                search: Some(Ok(NeteaseHttpResponse { status, body: String::new() })),
                ..Default::default()
            };
            let err = search_with_transport("晴天", "", &fake, Duration::from_secs(1)).expect_err("status");
            assert_eq!(err.code(), ErrorCode::Other);
            assert!(err.message().contains(&format!("网易云搜索 HTTP {status}")), "message={}", err.message());
        }
        let fake = FakeTransport {
            search: Some(Err(TransportError::Timeout("operation timed out; Cookie: MUSIC_U=secretvalue".to_owned()))),
            ..Default::default()
        };
        let err = search_with_transport("晴天", "", &fake, Duration::from_secs(1)).expect_err("timeout");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(err.message().starts_with("网易云搜索超时："), "message={}", err.message());
        assert!(err.message().contains("Cookie: ***"));
        assert!(!err.message().contains("secretvalue"));
        let fake = FakeTransport {
            search: Some(Err(TransportError::Network("connection refused; Cookie: MUSIC_U=secret2".to_owned()))),
            ..Default::default()
        };
        let err = search_with_transport("晴天", "", &fake, Duration::from_secs(1)).expect_err("network");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(err.message().starts_with("网易云搜索请求失败："));
        assert!(!err.message().contains("secret2"));
    }

    #[test]
    fn api_nonzero_and_bad_json_are_mapped() {
        let api_err = parse_netease_search_json(r#"{"code":400,"message":"参数错误"}"#, false).expect_err("api code");
        assert_eq!(api_err.code(), ErrorCode::Other);
        assert!(api_err.message().contains("code 400"));
        assert!(api_err.message().contains("参数错误"));
        let zero = parse_netease_search_json(r#"{"code":0,"message":"bad"}"#, false).expect_err("code 0");
        assert_eq!(zero.code(), ErrorCode::Other);
        let bad = parse_netease_search_json("not json", false).expect_err("bad json");
        assert_eq!(bad.code(), ErrorCode::Json);
        assert!(bad.message().starts_with("网易云搜索返回非 JSON："));
        assert!(!is_vip_from_account_json("not json"));
        assert!(is_vip_from_account_json(r#"{"code":200,"profile":{"vipType":11}}"#));
        assert!(!is_vip_from_account_json(r#"{"code":200,"profile":{"vipType":0}}"#));
        assert!(!is_vip_from_account_json(r#"{"code":301,"profile":{"vipType":11}}"#));
    }

    #[test]
    fn search_with_fake_transport_builds_eapi_and_weapi_requests() {
        let search_body = r#"{"code":200,"result":{"songs":[
            {"id":2668397359,"name":"晴天 (原唱 周杰伦)","ar":[{"name":"RyaVocal"}],"al":{"name":"晴天","picUrl":"http://p"},"dt":270000,"privilege":{"fl":0},"l":{"size":4000000}}
        ]}}"#;
        let account_body = r#"{"code":200,"profile":{"vipType":11}}"#;
        let fake = FakeTransport {
            search: ok(search_body),
            account: ok(account_body),
            ..Default::default()
        };
        let songs = search_with_transport("晴天", "MUSIC_U=secret; __csrf=x", &fake, Duration::from_secs(30)).expect("search");
        assert_eq!(songs.len(), 1, "大会员探测成功时保留 privilege.fl==0 曲目");
        assert_eq!(songs[0].id, "2668397359");
        assert_eq!(songs[0].artist, "RyaVocal");
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 2, "有 Cookie 时先搜索再探测账号");
        let (url, headers, body) = &calls[0];
        assert_eq!(url, SEARCH_API);
        let map = header_map(headers);
        assert_eq!(map.get("User-Agent").copied(), Some(USER_AGENT));
        assert_eq!(map.get("Referer").copied(), Some(REFERER));
        assert_eq!(map.get("Content-Type").copied(), Some("application/x-www-form-urlencoded"));
        assert_eq!(map.get("Cookie").copied(), Some("MUSIC_U=secret; __csrf=x; os=pc; appver=8.9.70"));
        assert_eq!(map.get("X-Forwarded-For"), map.get("X-Real-IP"));
        let ip = map.get("X-Forwarded-For").copied().unwrap_or("");
        assert_eq!(ip.split('.').count(), 4);
        let expected_params = encrypt_eapi(SEARCH_API, r#"{"limit":10,"offset":0,"s":"晴天","type":1}"#);
        assert_eq!(body, &format!("params={expected_params}"));
        let (account_url, account_headers, account_body) = &calls[1];
        assert_eq!(account_url, ACCOUNT_API);
        assert!(account_headers.iter().any(|(k, v)| k == "Cookie" && v == "MUSIC_U=secret; __csrf=x; os=pc; appver=8.9.70"));
        assert!(account_body.starts_with("encSecKey="));
        assert!(account_body.contains("&params="));
    }

    #[test]
    fn anonymous_search_does_not_call_account_api() {
        let fake = FakeTransport {
            search: ok(r#"{"code":200,"result":{"songs":[{"id":7,"name":"免费","privilege":{"fl":128000}}]}}"#),
            ..Default::default()
        };
        let songs = search_with_transport("晴天", "", &fake, Duration::from_secs(10)).expect("search");
        assert_eq!(songs.len(), 1);
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 1, "空 Cookie 不探测 VIP 账号");
        assert!(!calls[0].1.iter().any(|(k, _)| k == "Cookie"));
    }

    #[test]
    fn empty_keyword_is_rejected_without_transport_call() {
        let fake = FakeTransport::default();
        let err = search_with_transport("   ", "", &fake, Duration::from_secs(1)).expect_err("empty");
        assert_eq!(err.code(), ErrorCode::Other);
        assert!(fake.calls.borrow().is_empty());
    }
}
