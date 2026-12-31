//! L1 本地回环流代理：把「需要 Referer / User-Agent / Cookie 才能取」的音源直链，
//! 转成 WebView `<audio src>` 能加载的本地 URL。
//!
//! 背景：`Referer` 是 forbidden request header（MDN），前端 `fetch` / `<audio>` 无法设置；
//! 而 B站音频 CDN 直链要求 `Referer: https://www.bilibili.com/`，直接喂给 `<audio>` 会得到
//! `Failed to load because no supported source was found`（MEDIA_ERR_SRC_NOT_SUPPORTED）。
//! 社区通行做法是本地回环代理注入请求头并转发 Range（Tauri 官方文档也指出 Windows WebView2
//! 无自定义 scheme 支持、Rust 侧需自行提供 Content-Type 与 Range 支持）。
//!
//! 设计约束：只绑定 127.0.0.1 的随机端口；路径带一次性 token，避免其它本地进程蹭用；
//! 零新增 crate（仅 std + 既有 ureq）；所有 I/O 失败返回错误，不 unwrap / expect。
//! 纯逻辑（请求目标解析、percent-decode、Range、源站头、Content-Type）抽成 pub 函数并单测。
//! 请求头读取按社区慢速攻击防护口径：超时/不完整回 408，且并发连接数有上限。
//!
//! 提速：ureq 2.12.1 的 `Agent` 是 Clone 且内部 Arc 共享连接池（docs.rs/ureq/2.12.1）。
//! 另有 M3 并发 Range 分段预取（aria2 / yt-dlp 分片并发口径），条件性有效，见文件内小节。
//! `<audio>` 会连续发多个 Range 请求，若每个请求都 `AgentBuilder::new().build()`，
//! 每次都要重做 TCP/TLS 握手；进程内复用一个 Agent 即可复用空闲连接。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::l0::error::{AppError, ErrorCode};

/// 全局单例：进程启动时装配一次，命令层只读。
static PROXY: OnceLock<StreamProxy> = OnceLock::new();
/// 进程级 ureq Agent：clone 共享同一个连接池，避免每次 Range 重新握手。
static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
/// accept 监听线程是否已永久退出：避免 `get()` 继续返回已死代理。
static PROXY_DEAD: AtomicBool = AtomicBool::new(false);

/// 取共享 Agent（clone 很轻，内部 Arc；首次调用时按既有超时配置构建一次）。
fn agent() -> ureq::Agent {
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(15))
                .timeout_read(Duration::from_secs(60))
                .timeout(Duration::from_secs(120))
                .build()
        })
        .clone()
}

pub struct StreamProxy {
    pub port: u16,
    pub token: String,
}

impl StreamProxy {
    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

/// 已装配的代理；未启动返回 None（调用方据此如实报告，不伪造可用 URL）。
/// 监听线程已退出时返回 None，命令层如实报「本地流代理不可用」，不返回死代理地址。
pub fn get() -> Option<&'static StreamProxy> {
    if PROXY_DEAD.load(Ordering::SeqCst) { return None; }
    PROXY.get()
}

/// 启动回环代理线程。失败只返回错误，不影响主程序启动。
pub fn start() -> Result<(), AppError> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| {
        AppError::new(ErrorCode::Other, format!("本地流代理绑定失败：{}", crate::l0::mask::mask_log(&e.to_string())))
    })?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    if port == 0 {
        return Err(AppError::new(ErrorCode::Other, "本地流代理未取得有效端口"));
    }
    let token = make_token();
    let proxy = StreamProxy { port, token: token.clone() };
    if PROXY.set(proxy).is_err() {
        return Ok(()); // 已装配过：幂等
    }
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            match conn {
                Ok(stream) => {
                    let n = LIVE.fetch_add(1, Ordering::SeqCst);
                    if n >= MAX_CONNS {
                        LIVE.fetch_sub(1, Ordering::SeqCst);
                        drop(stream); // 到达上限直接关闭，不再起线程
                        continue;
                    }
                    let t = token.clone();
                    // spawn 失败时闭包不会执行，LIVE 已 fetch_add 却无人 fetch_sub，
                    // 会永久泄漏一个名额（MAX_CONNS=32 时约 32 次后代理拒所有连接）。
                    // 线程创建失败时 stream 随闭包一起 drop，这里只需回收计数。
                    if std::thread::Builder::new().spawn(move || {
                        let _ = serve(stream, &t);
                        LIVE.fetch_sub(1, Ordering::SeqCst);
                    })
                    .is_err()
                    {
                        LIVE.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                Err(e) => {
                    // 瞬时错误继续；永久性错误退出并登记不可用，避免 PROXY 仍为 Some 呈「假活」。
                    match e.kind() {
                        std::io::ErrorKind::Interrupted
                        | std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut => continue,
                        _ => {
                            PROXY_DEAD.store(true, Ordering::SeqCst);
                            break;
                        }
                    }
                }
            }
        }
    });
    Ok(())
}

/// 一次性 token：单调时间 + 单调计数 + 进程内静态地址（ASLR）混合，零新增 crate。
/// 依据 OWASP「不可预测令牌」口径提高同机枚举成本，但**非 CSPRNG**，属纵深防护：
/// 真正的边界仍是只绑 127.0.0.1 且不对外暴露端口，文档如实登记，不声称密码学安全。
static TOKEN_SEQ: AtomicU64 = AtomicU64::new(0);
fn make_token() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let seq = TOKEN_SEQ.fetch_add(1, Ordering::SeqCst);
    let salt = &PROXY as *const _ as u64;
    let mix = (nanos as u64) ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt ^ (std::process::id() as u64);
    format!("{mix:016x}{:016x}", (nanos as u64) ^ salt.rotate_left(17))
}

const MAX_HEAD: usize = 16 * 1024;
const CHUNK: usize = 64 * 1024;
/// 每连接一线程的上限：慢速/恶意连接不能无限制起线程耗尽资源。
/// 用 AtomicUsize 做活跃计数（社区做法：全局 live thread count，fetch_add/fetch_sub 配对）。
const MAX_CONNS: usize = 32;
static LIVE: AtomicUsize = AtomicUsize::new(0);

/// 解析请求行，取出 token 与原始直链（percent-encoded）。
/// 期望：`GET /<token>?u=<encoded> HTTP/1.1`。不合法一律 None，不猜测。
pub fn parse_target(line: &str) -> Option<(String, String)> {
    let mut it = line.split_whitespace();
    let method = it.next()?;
    let target = it.next()?;
    if method != "GET" && method != "HEAD" {
        return None;
    }
    let path = target.strip_prefix('/').unwrap_or(target);
    let (tok, query) = path.split_once('?')?;
    if tok.is_empty() {
        return None;
    }
    let mut encoded = None;
    for kv in query.split('&') {
        if let Some(v) = kv.strip_prefix("u=") {
            encoded = Some(v.to_owned());
        }
    }
    Some((tok.to_owned(), percent_decode(&encoded?)?))
}

/// 百分号解码（UTF-8 字节序列），非法转义返回 None。
pub fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 2 >= b.len() {
                return None;
            }
            let hi = hex(b[i + 1])?;
            let lo = hex(b[i + 2])?;
            out.push(hi * 16 + lo);
            i += 3;
        } else if b[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// 解析 `Range: bytes=start-end`（只取第一段），返回 (start, Option<end>)。
/// 不合法返回 None → 回源不带 Range，由源站决定返回 200 全量。
pub fn parse_range(value: &str) -> Option<(u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes=")?;
    let span = rest.split(',').next()?.trim();
    let (a, b) = span.split_once('-')?;
    if a.is_empty() {
        return None; // 不支持 suffix-range，避免误判
    }
    let start = a.parse::<u64>().ok()?;
    let end = if b.is_empty() { None } else { Some(b.parse::<u64>().ok()?) };
    match end {
        Some(e) if e < start => None,
        _ => Some((start, end)),
    }
}

/// 按源站注入必需请求头。B站 CDN 要 Referer + UA + Cookie；网易 CDN 要 UA + Referer；
/// 取 URL authority 中的 host（去 userinfo / 端口 / 路径 / query），不认裸子串。
/// 依据 OWASP SSRF 与社区 `sourceCookieHostAllowed` 口径：只对结构化解析出的 host 做判定，
/// `https://bilibili.com.evil.example/a` 与 `https://evil.example/?x=bilibili.com` 都不能命中。
fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let hostport = authority.rsplit('@').next()?;
    let host = if hostport.starts_with('[') {
        hostport.split(']').next()?.trim_start_matches('[')
    } else {
        hostport.split(':').next()?
    };
    if host.is_empty() { None } else { Some(host.to_ascii_lowercase()) }
}

/// host 等于域或为其子域后缀：尾点边界必须存在，避免 `evilbilibili.com` 之类误命中。
fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || (host.len() > domain.len()
        && host.ends_with(domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

/// 其它源只给通用 UA。Cookie 由调用方从既有 Cookie 文件读入，绝不在 URL 里出现。
pub fn origin_headers(url: &str, cookie: &str) -> Vec<(&'static str, String)> {
    const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/121.0.0.0 Safari/537.36";
    let mut h = vec![("User-Agent", UA.to_owned())];
    let host = match url_host(url) {
        Some(v) => v,
        None => return h,
    };
    if host_matches(&host, "bilibili.com") || host_matches(&host, "bilivideo.com") {
        h.push(("Referer", "https://www.bilibili.com/".to_owned()));
        if !cookie.is_empty() {
            h.push(("Cookie", cookie.to_owned()));
        }
    } else if host_matches(&host, "hdslb.com") {
        // B站图床（//i0.hdslb.com/...）同样校验 Referer；不向其发送登录 Cookie。
        h.push(("Referer", "https://www.bilibili.com/".to_owned()));
    } else if host_matches(&host, "music.126.net") || host_matches(&host, "music.163.com") {
        h.push(("Referer", "https://music.163.com/".to_owned()));
    }
    h
}

/// 按解析结果给 `<audio>` 正确的 Content-Type；Chromium 对错误/缺失 MIME 会报
/// "no supported source"，故必须显式给出。
pub fn content_type_for(ext: &str, url: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "m4a" | "mp4" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => {
            let u = url.to_ascii_lowercase();
            if u.contains(".m4a") || u.contains(".mp4") {
                "audio/mp4"
            } else if u.contains(".mp3") {
                "audio/mpeg"
            } else if u.contains(".webp") {
                "image/webp"
            } else if u.contains(".png") {
                "image/png"
            } else if u.contains(".gif") {
                "image/gif"
            } else if u.contains(".jpg") || u.contains(".jpeg") {
                "image/jpeg"
            } else {
                "application/octet-stream"
            }
        }
    }
}

/// 读 HTTP 头（到空行），返回 (请求行, 头行列表)。
/// 超时 / 读错 / 超上限 / 对端提前关闭导致头部不完整，一律返回错误，
/// 绝不把残缺字节当成正常结束继续解析（社区：请求头读取超时应回 408，而不是猜一个不完整的请求）。
fn read_head(stream: &mut TcpStream) -> Result<(String, Vec<String>), AppError> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let mut buf = Vec::with_capacity(1024);
    let mut one = [0u8; 1];
    loop {
        if buf.len() >= MAX_HEAD {
            return Err(AppError::new(ErrorCode::Other, "HTTP 请求头超过大小上限"));
        }
        match stream.read(&mut one) {
            Ok(0) => break, // 对端关闭；下面统一检查头部是否完整
            Ok(_) => buf.push(one[0]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {
                return Err(AppError::new(ErrorCode::Other, "读取 HTTP 请求头超时"));
            }
            Err(e) => {
                return Err(AppError::new(
                    ErrorCode::Io,
                    format!("读取 HTTP 请求头失败：{}", crate::l0::mask::mask_log(&e.to_string())),
                ));
            }
        }
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !buf.ends_with(b"\r\n\r\n") {
        return Err(AppError::new(ErrorCode::Other, "HTTP 请求头不完整"));
    }
    let head = String::from_utf8_lossy(&buf);
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("").to_owned();
    let rest: Vec<String> = lines.map(|l| l.to_owned()).collect();
    Ok((first, rest))
}

fn header_value<'a>(lines: &'a [String], name: &str) -> Option<&'a str> {
    lines.iter().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) { Some(v.trim()) } else { None }
    })
}

fn write_status(stream: &mut TcpStream, code: u16, reason: &str, extra: &[(&str, String)]) {
    let mut s = format!("HTTP/1.1 {code} {reason}\r\n");
    // 播放端以 CORS 模式加载音频；缺此头时 Web Audio 会把跨源媒体输出静音。
    s.push_str("Access-Control-Allow-Origin: *\r\n");
    for (k, v) in extra {
        s.push_str(k);
        s.push_str(": ");
        s.push_str(v);
        s.push_str("\r\n");
    }
    s.push_str("Connection: close\r\n\r\n");
    let _ = stream.write_all(s.as_bytes());
}

// ---------------------------------------------------------------------------
// M3 · 并发 Range 分段预取（aria2 `-x/--split`、yt-dlp `-N` 的本地代理版）
//
// 依据与限定（见 docs/M3并发预取落地说明.md）：
// - 起播关键路径只需前 START_SEGMENTS 段；把这 4 段由「串行 4 次 RTT」改成
//   「1 次取首段 + 3 个并发线程」，后续段后台预取、不阻塞首播。
// - 收益**仅在 CDN 限制每连接速率时成立**；aria2 官方指南明确「站点不限速每连接
//   时多连接不会更快」。故提供 SONGGRAB_M3_PREFETCH=0 关闭，且源站不支持 206 或
//   不给总长度时自动退回单连接路径，绝不伪造可拼接的响应。
// - 零新增 crate；回源线程用进程级共享 ureq Agent 的 clone（连接池复用）。
// ---------------------------------------------------------------------------

/// 并发度上限：对应实验 k=8；k>8 后首播收益饱和，再加只增握手与带宽。
const PREFETCH_K: usize = 8;
/// 分段大小：对应实验每段 256 KiB。
const SEGMENT_BYTES: u64 = 256 * 1024;
/// 单曲最多预取段数（对应实验 TOTAL_SEGMENTS=16，即约 4 MiB）。
const PREFETCH_MAX_SEGMENTS: usize = 16;
/// 起播所需连续段数（对应实验 START_SEGMENTS=4）。
const START_SEGMENTS: usize = 4;
/// 进程级缓存最多 64 段（约 16 MiB），LRU 淘汰。
const MAX_CACHED_SEGMENTS: usize = 64;
/// 后台预取线程上限，避免无限起线程。
const MAX_INFLIGHT: usize = 8;
static INFLIGHT: AtomicUsize = AtomicUsize::new(0);
static M3_ENABLED: OnceLock<bool> = OnceLock::new();

/// 默认启用；真机抓包确认 CDN 不限制每连接速率后用 `=0` 关闭，避免白付握手与带宽。
fn prefetch_enabled() -> bool {
    *M3_ENABLED.get_or_init(|| match std::env::var("SONGGRAB_M3_PREFETCH") {
        Ok(v) => v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"),
        Err(_) => true,
    })
}

struct CacheState {
    /// 键含源站声明的总长度：同一 URL 指向不同长度的资源时不串段（不引入 ETag 等未实测身份）。
    segs: std::collections::HashMap<(String, u64, u64), std::sync::Arc<Vec<u8>>>,
    order: std::collections::VecDeque<(String, u64, u64)>,
    totals: std::collections::HashMap<String, u64>,
}

struct SegmentCache {
    state: std::sync::Mutex<CacheState>,
}

impl SegmentCache {
    /// 锁中毒时不静默丢弃：取回被污染的 guard 继续服务（与 netease_resolve 口径一致）。
    fn lock_state(&self) -> std::sync::MutexGuard<'_, CacheState> {
        match self.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }
    fn get(&self, url: &str, idx: u64, total: u64) -> Option<std::sync::Arc<Vec<u8>>> {
        let mut st = self.lock_state();
        let key = (url.to_owned(), idx, total);
        let v = st.segs.get(&key)?.clone();
        if let Some(p) = st.order.iter().position(|k| *k == key) {
            st.order.remove(p);
        }
        st.order.push_back(key);
        Some(v)
    }
    fn put(&self, url: &str, idx: u64, total: u64, data: Vec<u8>) {
        let mut st = self.lock_state();
        let key = (url.to_owned(), idx, total);
        if !st.segs.contains_key(&key) {
            st.order.push_back(key.clone());
        }
        st.segs.insert(key, std::sync::Arc::new(data));
        st.totals.insert(url.to_owned(), total);
        while st.segs.len() > MAX_CACHED_SEGMENTS {
            match st.order.pop_front() {
                Some(old) => { st.segs.remove(&old); }
                None => break,
            }
        }
    }
    fn total(&self, url: &str) -> Option<u64> {
        self.lock_state().totals.get(url).copied()
    }
}

static CACHE: OnceLock<SegmentCache> = OnceLock::new();
fn cache() -> &'static SegmentCache {
    CACHE.get_or_init(|| SegmentCache {
        state: std::sync::Mutex::new(CacheState {
            segs: std::collections::HashMap::new(),
            order: std::collections::VecDeque::new(),
            totals: std::collections::HashMap::new(),
        }),
    })
}

/// 解析 `Content-Range: bytes 0-262143/1234567` 为 (first, last, total)。
/// RFC 7233：消费者必须检查每个 206 的区间，不能只信任斜杠后的总长度。
pub fn content_range(v: &str) -> Option<(u64, u64, u64)> {
    let rest = v.trim().strip_prefix("bytes ")?;
    let (span, total) = rest.split_once('/')?;
    if total.trim() == "*" {
        return None;
    }
    let (a, b) = span.trim().split_once('-')?;
    let first = a.parse::<u64>().ok()?;
    let last = b.parse::<u64>().ok()?;
    let total = total.trim().parse::<u64>().ok()?;
    if last < first || total <= last || total == 0 {
        return None;
    }
    Some((first, last, total))
}

/// 只取总长度的兼容包装（单测与文档引用）。
pub fn content_range_total(v: &str) -> Option<u64> {
    content_range(v).map(|(_, _, n)| n)
}

/// 取回一个分段并写入缓存；返回源站给出的总长度。任何失败都上抛，由调用方退回单连接。
fn fetch_segment(url: &str, cookie: &str, idx: u64, total: Option<u64>) -> Result<u64, AppError> {
    let a = idx.checked_mul(SEGMENT_BYTES)
        .ok_or_else(|| AppError::new(ErrorCode::Other, "分段起点溢出"))?;
    let b = match total {
        Some(t) => t.saturating_sub(1).min(a + SEGMENT_BYTES - 1),
        None => a + SEGMENT_BYTES - 1,
    };
    if b < a {
        return Err(AppError::new(ErrorCode::Other, "分段范围为空"));
    }
    let agent = agent();
    let mut req = agent.get(url);
    for (k, v) in origin_headers(url, cookie) {
        req = req.set(k, &v);
    }
    let resp = req.set("Range", &format!("bytes={a}-{b}")).call()
        .map_err(|_| AppError::new(ErrorCode::Other, "分段回源失败"))?;
    if resp.status() != 206 {
        return Err(AppError::new(ErrorCode::Other, "源站不支持 Range，退回单连接"));
    }
    let (first, last, real_total) = resp.header("Content-Range").and_then(content_range)
        .ok_or_else(|| AppError::new(ErrorCode::Other, "分段响应缺少有效 Content-Range"))?;
    // 起点必须与请求一致，终点不得超过请求上限，总长度必须容纳该区间。
    if first != a || last > b || last < a {
        return Err(AppError::new(ErrorCode::Other, "分段响应区间与请求不符"));
    }
    let expect = (last - first + 1) as usize;
    if expect > SEGMENT_BYTES as usize {
        return Err(AppError::new(ErrorCode::Other, "分段响应超出单段上限"));
    }
    let mut reader = resp.into_reader();
    let mut data: Vec<u8> = Vec::with_capacity(SEGMENT_BYTES as usize);
    let mut buf = vec![0u8; CHUNK];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Err(_) => return Err(AppError::new(ErrorCode::Other, "分段传输中断，不缓存")),
            Ok(n) => {
                if data.len() + n > expect {
                    return Err(AppError::new(ErrorCode::Other, "分段响应超出声明长度"));
                }
                data.extend_from_slice(&buf[..n]);
            }
        }
    }
    if data.len() != expect {
        return Err(AppError::new(ErrorCode::Other, "分段长度与源站声明不符，退回单连接"));
    }
    cache().put(url, idx, real_total, data);
    Ok(real_total)
}

/// 按 compare_exchange 申请后台批量任务名额；任何时刻活跃数严格不超过 MAX_INFLIGHT。
fn try_acquire_inflight() -> bool {
    let mut cur = INFLIGHT.load(Ordering::SeqCst);
    loop {
        if cur >= MAX_INFLIGHT {
            return false;
        }
        match INFLIGHT.compare_exchange(cur, cur + 1, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return true,
            Err(actual) => cur = actual,
        }
    }
}

/// 同步补齐**连续**窗口 `[first, first+START_SEGMENTS)`，其余候选段后台预取（不阻塞首播）。
fn prefetch_window(url: &str, cookie: &str, first: u64) -> Result<u64, AppError> {
    let known = cache().total(url);
    let total = fetch_segment(url, cookie, first, known)?;
    let seg_count = total.saturating_add(SEGMENT_BYTES - 1) / SEGMENT_BYTES;
    let u = url.to_owned();
    let c = cookie.to_owned();

    // 关键路径：直接检查连续窗口的每一段，不从「缺失列表」截断数量替代窗口。
    let critical: Vec<u64> = (first + 1..(first + START_SEGMENTS as u64).min(seg_count))
        .filter(|i| cache().get(&u, *i, total).is_none())
        .collect();
    std::thread::scope(|s| {
        for seg_idx in &critical {
            let i = *seg_idx;
            let uu = u.clone();
            let cc = c.clone();
            s.spawn(move || {
                let _ = fetch_segment(&uu, &cc, i, Some(total));
            });
        }
    });
    // scope 只保证线程结束、不保证成功；逐段复核后才兑现「前 4 段可用」。
    for i in first..(first + START_SEGMENTS as u64).min(seg_count) {
        if cache().get(&u, i, total).is_none() {
            return Err(AppError::new(ErrorCode::Other, "起播连续窗口未齐"));
        }
    }

    let mut want: Vec<u64> = Vec::new();
    let mut idx = first + START_SEGMENTS as u64;
    while idx < seg_count && want.len() + START_SEGMENTS < PREFETCH_MAX_SEGMENTS {
        if cache().get(&u, idx, total).is_none() {
            want.push(idx);
        }
        idx += 1;
    }
    let rest: Vec<u64> = want.into_iter().take(PREFETCH_K).collect();
    if !rest.is_empty() && try_acquire_inflight()
        && std::thread::Builder::new().spawn(move || {
            for i in rest {
                let _ = fetch_segment(&u, &c, i, Some(total));
            }
            INFLIGHT.fetch_sub(1, Ordering::SeqCst);
        }).is_err()
    {
        INFLIGHT.fetch_sub(1, Ordering::SeqCst);
    }
    Ok(total)
}

/// 命中缓存则写出正确的 206 + Content-Range；返回 false 表示**未写任何字节**，可安全退回单连接。
fn serve_cached(stream: &mut TcpStream, url: &str, cookie: &str, start: u64) -> bool {
    if !start.is_multiple_of(SEGMENT_BYTES) {
        return false;
    }
    let idx = start / SEGMENT_BYTES;
    let mut found: Option<(u64, std::sync::Arc<Vec<u8>>)> = None;
    if let Some(t) = cache().total(url) {
        if start < t {
            if let Some(seg) = cache().get(url, idx, t) {
                found = Some((t, seg));
            }
        }
    }
    let (total, seg) = match found {
        Some(v) => v,
        None => match prefetch_window(url, cookie, idx) {
            Ok(t) => match cache().get(url, idx, t) {
                Some(v) => (t, v),
                None => return false,
            },
            Err(_) => return false,
        },
    };
    // 长度与区间必须与源站声明一致；短尾段/陈旧缓存一律退回，绝不给出越界 Content-Range。
    if start >= total || seg.is_empty() {
        return false;
    }
    let expect = (total - start).min(SEGMENT_BYTES) as usize;
    if seg.len() != expect || start + seg.len() as u64 > total {
        return false;
    }
    let end = start + seg.len() as u64 - 1;
    let extra: Vec<(&str, String)> = vec![
        ("Content-Type", content_type_for("", url).to_owned()),
        ("Accept-Ranges", "bytes".to_owned()),
        ("Content-Length", seg.len().to_string()),
        ("Content-Range", format!("bytes {start}-{end}/{total}")),
    ];
    write_status(stream, 206, "Partial Content", &extra);
    let _ = stream.write_all(seg.as_slice());
    true
}

fn serve(mut stream: TcpStream, token: &str) -> Result<(), AppError> {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let (line, heads) = match read_head(&mut stream) {
        Ok(v) => v,
        Err(_) => {
            // RFC 9110 408：服务器在等待时间内没收到完整请求。
            write_status(&mut stream, 408, "Request Timeout", &[]);
            return Ok(());
        }
    };
    let (tok, url) = match parse_target(&line) {
        Some(v) => v,
        None => {
            write_status(&mut stream, 400, "Bad Request", &[]);
            return Ok(());
        }
    };
    if tok != token {
        write_status(&mut stream, 403, "Forbidden", &[]);
        return Ok(());
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        write_status(&mut stream, 400, "Bad Request", &[]);
        return Ok(());
    }
    let cookie = crate::l1::tools::default_cookie_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| crate::l1::bili_link::bili_cookie_header_from_text(&t))
        .unwrap_or_default();
    let range = header_value(&heads, "Range").and_then(parse_range);

    // 只在「单段对齐请求」上走并发缓存：不猜测非对齐/跨段 Range 的拼接语义。
    if prefetch_enabled() {
        if let Some((start, end)) = range {
            let single = match end {
                None => true,
                Some(e) => e == start + SEGMENT_BYTES - 1,
            };
            if single && serve_cached(&mut stream, &url, &cookie, start) {
                return Ok(());
            }
        }
    }
    serve_direct_with(&mut stream, &url, &cookie, range)
}

/// 原有单连接流式转发路径：条件不满足时完整保留既有行为，不 unwrap / expect。
fn serve_direct_with(stream: &mut TcpStream, url: &str, cookie: &str, range: Option<(u64, Option<u64>)>) -> Result<(), AppError> {
    let agent = agent(); // 共享连接池；不再每个 Range 请求新建 Agent
    let mut req = agent.get(url);
    for (k, v) in origin_headers(url, cookie) {
        req = req.set(k, &v);
    }
    if let Some((start, end)) = range {
        let r = match end {
            Some(e) => format!("bytes={start}-{e}"),
            None => format!("bytes={start}-"),
        };
        req = req.set("Range", &r);
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(_) => {
            write_status(stream, 502, "Bad Gateway", &[]);
            return Ok(());
        }
    };
    let status = resp.status();
    let ctype = content_type_for("", url).to_owned();
    let mut extra: Vec<(&str, String)> = vec![("Content-Type", ctype), ("Accept-Ranges", "bytes".to_owned())];
    let mut declared: Option<u64> = None;
    for k in ["Content-Length", "Content-Range"] {
        if let Some(v) = resp.header(k) {
            // RFC 9110：Content-Range 只属于 206；非 206 改写成 200 后绝不能透传。
            if k == "Content-Range" && status != 206 {
                continue;
            }
            if k == "Content-Length" {
                declared = v.parse::<u64>().ok();
            }
            extra.push((k, v.to_owned()));
        }
    }
    let code: u16 = if status == 206 { 206 } else { 200 };
    let reason = if code == 206 { "Partial Content" } else { "OK" };
    write_status(stream, code, reason, &extra);

    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; CHUNK];
    let mut written = 0u64;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            // 回源中断不能当 EOF：上抛使连接提前关闭，而不是伪装成完整响应。
            // 头部已写出，按 HTTP 语义唯一能做的即是关闭连接（Connection: close）。
            Err(e) => return Err(AppError::new(
                ErrorCode::Other,
                format!("回源读取中断：{}", crate::l0::mask::mask_log(&e.to_string())),
            )),
            Ok(n) => {
                if stream.write_all(&buf[..n]).is_err() {
                    break; // 客户端主动断开，正常收尾
                }
                written += n as u64;
            }
        }
    }
    if let Some(d) = declared {
        if written != d {
            return Err(AppError::new(ErrorCode::Other,
                format!("回源响应不完整：声明 {d} 字节，实际 {written} 字节")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_parsing_is_strict() {
        assert_eq!(parse_target("GET /abc?u=https%3A%2F%2Fx.test%2Fa.m4a HTTP/1.1"),
                   Some(("abc".to_owned(), "https://x.test/a.m4a".to_owned())));
        assert_eq!(parse_target("POST /abc?u=x HTTP/1.1"), None);
        assert_eq!(parse_target("GET /abc HTTP/1.1"), None);
        assert_eq!(parse_target("GET /?u=x HTTP/1.1"), None);
    }

    #[test]
    fn percent_decode_handles_utf8_and_bad_escape() {
        assert_eq!(percent_decode("%E4%B8%AD%E6%96%87"), Some("中文".to_owned()));
        assert_eq!(percent_decode("a+b"), Some("a b".to_owned()));
        assert_eq!(percent_decode("%ZZ"), None);
        assert_eq!(percent_decode("%E4%B8"), None); // 非 UTF-8
    }

    #[test]
    fn range_parsing() {
        assert_eq!(parse_range("bytes=0-"), Some((0, None)));
        assert_eq!(parse_range("bytes=100-200"), Some((100, Some(200))));
        assert_eq!(parse_range("bytes=200-100"), None);
        assert_eq!(parse_range("bytes=-500"), None);
        assert_eq!(parse_range("items=1-2"), None);
    }

    #[test]
    fn origin_headers_inject_referer_only_for_known_cdn() {
        let b = origin_headers("https://upos-sz-mirrorali.bilivideo.com/a.m4s", "SESSDATA=x");
        assert!(b.iter().any(|(k, v)| *k == "Referer" && v == "https://www.bilibili.com/"));
        assert!(b.iter().any(|(k, v)| *k == "Cookie" && v == "SESSDATA=x"));
        let i = origin_headers("https://i0.hdslb.com/bfs/archive/cover.jpg", "SESSDATA=x");
        assert!(i.iter().any(|(k, v)| *k == "Referer" && v == "https://www.bilibili.com/"));
        assert!(!i.iter().any(|(k, _)| *k == "Cookie"));
        let n = origin_headers("https://m801.music.126.net/a.mp3", "SESSDATA=x");
        assert!(n.iter().any(|(k, v)| *k == "Referer" && v == "https://music.163.com/"));
        assert!(!n.iter().any(|(k, _)| *k == "Cookie"));
        let o = origin_headers("https://cdn.example.com/a.mp3", "SESSDATA=x");
        assert!(!o.iter().any(|(k, _)| *k == "Referer" || *k == "Cookie"));
    }

    #[test]
    fn origin_headers_rejects_host_spoofing() {
        // 子串绕过回归：域名必须来自 URL 的 host，且等于或为子域后缀。
        let evil = [
            "https://bilibili.com.evil.example/a.m4s",
            "https://evil.example/?x=bilibili.com",
            "https://evil.example/bilibili.com/a.m4s",
            "https://m801.music.126.net.attacker.test/a.mp3",
            "https://music.163.com@evil.example/a.mp3",
        ];
        for u in evil {
            let h = origin_headers(u, "SESSDATA=secret");
            assert!(h.iter().all(|(k, _)| *k != "Cookie"), "不应注入 Cookie: {u}");
            assert!(h.iter().all(|(k, _)| *k != "Referer"), "不应注入 Referer: {u}");
        }
        // 合法子域仍按原口径注入
        let ok = origin_headers("https://upos-sz-mirrorali.bilivideo.com/a.m4s", "SESSDATA=x");
        assert!(ok.iter().any(|(k, v)| *k == "Cookie" && v == "SESSDATA=x"));
        assert!(ok.iter().any(|(k, v)| *k == "Referer" && v == "https://www.bilibili.com/"));
    }

    #[test]
    fn host_matches_requires_dot_boundary() {
        assert!(host_matches("bilibili.com", "bilibili.com"));
        assert!(host_matches("i0.hdslb.com", "hdslb.com"));
        assert!(!host_matches("evilbilibili.com", "bilibili.com"));
        assert!(!host_matches("bilibili.com.evil.example", "bilibili.com"));
        assert_eq!(url_host("https://user:pw@Music.163.Com:8443/a?x=1"), Some("music.163.com".to_owned()));
        assert_eq!(url_host("https://evil.example/?x=bilibili.com"), Some("evil.example".to_owned()));
    }


    #[test]
    fn mime_is_explicit() {
        assert_eq!(content_type_for("m4a", ""), "audio/mp4");
        assert_eq!(content_type_for("mp3", ""), "audio/mpeg");
        assert_eq!(content_type_for("", "https://x.test/a.m4a?token=1"), "audio/mp4");
        assert_eq!(content_type_for("jpg", ""), "image/jpeg");
        assert_eq!(content_type_for("", "https://i0.hdslb.com/bfs/archive/cover.jpg@400w.webp"), "image/webp");
        assert_eq!(content_type_for("", "https://x.test/a.bin"), "application/octet-stream");
    }
}

#[cfg(test)]
mod timeout_tests {
    use super::*;

    #[test]
    fn conn_limit_is_positive_and_bounded() {
        const { assert!(MAX_CONNS > 0 && MAX_CONNS <= 128); };
    }

    #[test]
    fn live_counter_starts_at_zero() {
        // 单测进程内代理未启动；只验证计数语义自洽，不启动真实监听。
        let before = LIVE.load(Ordering::SeqCst);
        let n = LIVE.fetch_add(1, Ordering::SeqCst);
        assert_eq!(n, before);
        LIVE.fetch_sub(1, Ordering::SeqCst);
        assert_eq!(LIVE.load(Ordering::SeqCst), before);
    }
}


#[cfg(test)]
mod m3_tests {
    use super::*;

    #[test]
    fn content_range_parses_full_interval() {
        assert_eq!(content_range("bytes 0-262143/1234567"), Some((0, 262143, 1234567)));
        assert_eq!(content_range("bytes 262144-299999/300000"), Some((262144, 299999, 300000)));
        assert_eq!(content_range("bytes 100-99/1000"), None); // last < first
        assert_eq!(content_range("bytes 0-999/1000"), Some((0, 999, 1000)));
        assert_eq!(content_range("bytes 0-999/999"), None); // total <= last
        assert_eq!(content_range("bytes 0-262143/*"), None);
        assert_eq!(content_range("items 0-1/2"), None);
    }

    #[test]
    fn content_range_total_parses_strictly() {
        assert_eq!(content_range_total("bytes 0-262143/1234567"), Some(1234567));
        assert_eq!(content_range_total("bytes 262144-524287/1234567"), Some(1234567));
        assert_eq!(content_range_total("bytes 0-262143/*"), None);
        assert_eq!(content_range_total("bytes 0-262143/0"), None);
        assert_eq!(content_range_total("items 0-1/2"), None);
        assert_eq!(content_range_total(""), None);
    }

    #[test]
    fn prefetch_constants_match_experiment_k8() {
        const { assert!(PREFETCH_K == 8); };
        const { assert!(SEGMENT_BYTES == 256 * 1024); };
        const { assert!(START_SEGMENTS == 4); };
        const { assert!(PREFETCH_MAX_SEGMENTS == 16); };
        const { assert!(MAX_CACHED_SEGMENTS >= PREFETCH_MAX_SEGMENTS); };
        const { assert!(MAX_INFLIGHT > 0 && MAX_INFLIGHT <= PREFETCH_K); };
    }

    #[test]
    fn segment_cache_is_lru_and_bounded() {
        let c = SegmentCache {
            state: std::sync::Mutex::new(CacheState {
                segs: std::collections::HashMap::new(),
                order: std::collections::VecDeque::new(),
                totals: std::collections::HashMap::new(),
            }),
        };
        c.put("https://x.test/a.m4a", 0, 1000, vec![1u8, 2, 3]);
        assert_eq!(c.total("https://x.test/a.m4a"), Some(1000));
        assert_eq!(c.get("https://x.test/a.m4a", 0, 1000).map(|v| v.len()), Some(3));
        assert!(c.get("https://x.test/a.m4a", 0, 2000).is_none()); // 键绑定 total
        for i in 0..MAX_CACHED_SEGMENTS + 4 {
            c.put("https://x.test/a.m4a", i as u64 + 1, 1000, vec![0u8]);
        }
        assert!(c.lock_state().segs.len() <= MAX_CACHED_SEGMENTS);
    }

    #[test]
    fn inflight_counter_is_balanced() {
        let before = INFLIGHT.load(Ordering::SeqCst);
        let n = INFLIGHT.fetch_add(1, Ordering::SeqCst);
        assert_eq!(n, before);
        INFLIGHT.fetch_sub(1, Ordering::SeqCst);
        assert_eq!(INFLIGHT.load(Ordering::SeqCst), before);
    }

    type OriginProbe = (String, std::sync::Arc<AtomicUsize>, std::sync::Arc<std::sync::Mutex<Vec<(u64, u64)>>>);

    fn encode_url(u: &str) -> String {
        let mut out = String::new();
        for b in u.bytes() {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }

    fn read_proxy_response(mut c: TcpStream) -> (String, Vec<u8>) {
        let mut buf = Vec::new();
        let mut one = [0u8; 1];
        let mut split = None;
        loop {
            assert!(c.read(&mut one).unwrap_or(0) > 0, "代理提前关闭");
            buf.push(one[0]);
            if buf.ends_with(b"\r\n\r\n") && split.is_none() {
                split = Some(buf.len());
            }
            if let Some(s) = split {
                let head = String::from_utf8_lossy(&buf[..s]).into_owned();
                let len = head.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case("Content-Length") { v.trim().parse::<usize>().ok() } else { None }
                }).unwrap_or(0);
                if buf.len() >= s + len {
                    return (head.to_string(), buf[s..s + len].to_vec());
                }
            }
        }
    }

    /// 本地限速回源站：每 64 KiB 延迟一次，模拟「每连接限速」的 CDN。
    /// 返回 (基础URL, 并发峰值, 收到的 Range 区间列表)。
    fn spawn_throttled_origin(
        total: u64,
        delay: Duration,
        support_range: bool,
    ) -> OriginProbe {
        let ln = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = ln.local_addr().unwrap().port();
        let peak = std::sync::Arc::new(AtomicUsize::new(0));
        let ranges = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let p2 = peak.clone();
        let r2 = ranges.clone();
        std::thread::spawn(move || {
            for conn in ln.incoming() {
                let Ok(mut c) = conn else { break };
                let p3 = p2.clone();
                let r3 = r2.clone();
                std::thread::spawn(move || {
                    let active = p3.fetch_add(1, Ordering::SeqCst) + 1;
                    let mut cur = p3.load(Ordering::SeqCst);
                    while cur < active {
                        match p3.compare_exchange_weak(cur, active, Ordering::SeqCst, Ordering::SeqCst) {
                            Ok(_) => break,
                            Err(v) => cur = v,
                        }
                    }
                    let mut buf = Vec::new();
                    let mut one = [0u8; 1];
                    while !buf.ends_with(b"\r\n\r\n") {
                        if c.read(&mut one).unwrap_or(0) == 0 { return; }
                        buf.push(one[0]);
                    }
                    let head = String::from_utf8_lossy(&buf).into_owned();
                    let range = head.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.trim().eq_ignore_ascii_case("Range") { parse_range(v) } else { None }
                    });
                    let (a, b, status) = match (support_range, range) {
                        (true, Some((a, None))) => (a, (a + SEGMENT_BYTES - 1).min(total - 1), 206),
                        (true, Some((a, Some(e)))) => (a, e.min(total - 1), 206),
                        _ => (0, total - 1, 200),
                    };
                    r3.lock().unwrap().push((a, b));
                    let len = b - a + 1;
                    let reason = if status == 206 { "Partial Content" } else { "OK" };
                    let mut resp = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: audio/mp4\r\nAccept-Ranges: bytes\r\nContent-Length: {len}\r\nConnection: close\r\n");
                    if status == 206 {
                        resp.push_str(&format!("Content-Range: bytes {a}-{b}/{total}\r\n"));
                    }
                    resp.push_str("\r\n");
                    if c.write_all(resp.as_bytes()).is_err() { return; }
                    let mut sent = 0u64;
                    while sent < len {
                        let n = (len - sent).min(64 * 1024) as usize;
                        let chunk: Vec<u8> = (a + sent..a + sent + n as u64).map(|i| (i % 251) as u8).collect();
                        if c.write_all(&chunk).is_err() { break; }
                        sent += n as u64;
                        if sent < len { std::thread::sleep(delay); }
                    }
                });
            }
        });
        (format!("http://127.0.0.1:{port}/a.m4a"), peak, ranges)
    }

    #[test]
    fn m3_prefetch_is_concurrent_and_caches_aligned_segments() {
        start().ok();
        let proxy = get().expect("代理已启动");
        let (url, peak, ranges) = spawn_throttled_origin(2 * SEGMENT_BYTES, Duration::from_millis(25), true);
        let req = format!("GET /{}?u={} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=0-{}\r\n\r\n",
            proxy.token, encode_url(&url), SEGMENT_BYTES - 1);
        let mut c = TcpStream::connect(("127.0.0.1", proxy.port)).unwrap();
        c.write_all(req.as_bytes()).unwrap();
        let (head, body) = read_proxy_response(c);
        assert!(head.contains("206"), "首段应为 206，实际：{head}");
        assert!(head.contains(&format!("Content-Range: bytes 0-{}/{}", SEGMENT_BYTES - 1, 2 * SEGMENT_BYTES)));
        assert_eq!(body.len(), SEGMENT_BYTES as usize);
        assert!(body.iter().enumerate().all(|(i, &v)| v == (i % 251) as u8));
        assert!(peak.load(Ordering::SeqCst) >= 2, "M3 关键路径应并发回源，实测并发峰值={}", peak.load(Ordering::SeqCst));

        let before = ranges.lock().unwrap().len();
        let mut c2 = TcpStream::connect(("127.0.0.1", proxy.port)).unwrap();
        c2.write_all(req.as_bytes()).unwrap();
        let (_, body2) = read_proxy_response(c2);
        assert_eq!(body2, body);
        assert_eq!(ranges.lock().unwrap().len(), before, "已缓存段不应再次回源");
    }

    #[test]
    fn m3_falls_back_safely_for_non_aligned_range_and_200_origin() {
        start().ok();
        let proxy = get().expect("代理已启动");
        let (url, _, ranges) = spawn_throttled_origin(SEGMENT_BYTES, Duration::ZERO, true);
        let req = format!("GET /{}?u={} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=100-200\r\n\r\n",
            proxy.token, encode_url(&url));
        let mut c = TcpStream::connect(("127.0.0.1", proxy.port)).unwrap();
        c.write_all(req.as_bytes()).unwrap();
        let (head, body) = read_proxy_response(c);
        assert!(head.contains("206"));
        assert_eq!(body.len(), 101);
        assert!(ranges.lock().unwrap().contains(&(100, 200)));

        let (url2, _, _) = spawn_throttled_origin(SEGMENT_BYTES, Duration::ZERO, false);
        let req2 = format!("GET /{}?u={} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=0-{}\r\n\r\n",
            proxy.token, encode_url(&url2), SEGMENT_BYTES - 1);
        let mut c2 = TcpStream::connect(("127.0.0.1", proxy.port)).unwrap();
        c2.write_all(req2.as_bytes()).unwrap();
        let (head2, body2) = read_proxy_response(c2);
        assert!(head2.contains("200"), "源站不支持 Range 时应退回单连接 200，实际：{head2}");
        assert_eq!(body2.len(), SEGMENT_BYTES as usize);
    }

    #[test]
    fn status_responses_allow_cross_origin_audio() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let mut client = TcpStream::connect(addr).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        write_status(&mut server, 206, "Partial Content", &[("Content-Type", "audio/mp4".to_owned())]);
        drop(server);
        let mut reply = String::new();
        client.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 206 Partial Content\r\n"));
        assert!(reply.contains("Access-Control-Allow-Origin: *\r\n"));
        assert!(reply.contains("Content-Type: audio/mp4\r\n"));
    }
}
