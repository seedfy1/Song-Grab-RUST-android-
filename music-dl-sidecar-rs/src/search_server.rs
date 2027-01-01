//! 对齐 Go `cmd/music-dl-sidecar/search_server.go`（隐藏常驻命令 `search-server`）。
//!
//! stdout 第一行 `PORT:<port>` 后不再写业务 JSON；父进程用 127.0.0.1:<port>/search 查询。
//! 契约逐项一致：仅 GET、参数校验、多源并发、未知源/单源错误静默跳过、先 source 后 name 排序、
//! CORS + JSON 响应头、7 字段 song、ReadTimeout 30s / WriteTimeout 60s。

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;

use crate::commands::CookieStore;
use crate::registry;

/// 与上游 `searchServerSong` 完全一致：只暴露 7 个字段，不透传 Song.Extra / URL。
#[derive(Debug, Clone, Serialize)]
struct SearchServerSong {
    id: String,
    name: String,
    artist: String,
    album: String,
    duration: i64,
    source: String,
    cover: String,
}

/// `runSearchServer` 是常驻入口：stdout 第一行 PORT:<port> 后不再写业务 JSON。
pub fn serve(store: &CookieStore) -> Result<(), String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("listen for local search: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("write local search port: {e}"))?
        .port();
    // 对应 Go `fmt.Fprintf(stdout, "PORT:%d\n", port)` + `Sync()`：立即把端口交给父进程。
    println!("PORT:{port}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    for incoming in listener.incoming() {
        let stream = match incoming {
            Ok(s) => s,
            Err(e) => return Err(format!("serve local search: {e}")),
        };
        let store = store.clone();
        let _ = std::thread::Builder::new()
            .name("search-server-request".to_owned())
            .spawn(move || handle_connection(stream, &store));
    }
    Ok(())
}

/// Go `http.Server` 默认 `MaxHeaderBytes = 1 << 20`；超限返回 431 并关闭连接。
const MAX_HEADER_BYTES: usize = 1 << 20;

fn handle_connection(stream: TcpStream, store: &CookieStore) {
    // Go `http.Server{ReadTimeout: 30s, WriteTimeout: 60s}` 的连接级 deadline 口径。
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let mut stream_for_write = stream;
    // HTTP/1.1 keep-alive：同一连接可承载多次 GET，与 Go http.Server 默认行为一致。
    loop {
        let mut request_line = String::new();
        let n = match reader.read_line(&mut request_line) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let mut header_bytes = n;
        let mut connection_close = false;
        loop {
            let mut line = String::new();
            let read = match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(read) => read,
            };
            header_bytes += read;
            if header_bytes > MAX_HEADER_BYTES {
                write_error(
                    &mut stream_for_write,
                    431,
                    "Request Header Fields Too Large",
                );
                return;
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                break;
            }
            if trimmed.eq_ignore_ascii_case("Connection: close") {
                connection_close = true;
            }
        }
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_owned();
        let target = parts.next().unwrap_or("").to_owned();
        let version = parts.next().unwrap_or("").to_owned();
        let keep_alive = version != "HTTP/1.0" && !connection_close;
        let should_close =
            handle_request(&mut stream_for_write, &method, &target, store, keep_alive);
        if should_close || !keep_alive {
            return;
        }
    }
}

/// 返回是否关闭连接（错误响应一律关闭，与 Go http.Error 口径一致）。
fn handle_request(
    stream: &mut TcpStream,
    method: &str,
    target: &str,
    store: &CookieStore,
    keep_alive: bool,
) -> bool {
    if method != "GET" {
        write_error(stream, 405, "method not allowed");
        return true;
    }
    let (path, raw_query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    if path != "/search" {
        write_error(stream, 404, "404 page not found");
        return true;
    }
    let query = parse_query(raw_query);
    let keyword = query
        .get("keyword")
        .cloned()
        .unwrap_or_default()
        .trim()
        .to_owned();
    let sources_param = query
        .get("sources")
        .cloned()
        .unwrap_or_default()
        .trim()
        .to_owned();
    if keyword.is_empty() {
        write_error(stream, 400, "missing keyword");
        return true;
    }
    if sources_param.is_empty() {
        write_error(stream, 400, "missing sources");
        return true;
    }
    let sources: Vec<String> = sources_param.split(',').map(|s| s.to_owned()).collect();
    let (songs, total) = search_all_with_total(&keyword, &sources, store);
    // 与 Go `json.NewEncoder(w).Encode(map[string]interface{}{...})` 同键序、同字段、同尾换行。
    let body = format!(
        "{}\n",
        serde_json::to_string(&json!({
            "keyword": keyword,
            "sources": sources,
            "songs": songs,
            "total": total,
        }))
        .unwrap_or_default()
    );
    write_json(stream, &body, keep_alive);
    false
}

/// 与 Go 一致：按 sources 逗号拆分并发查询；未知源与单源错误静默跳过。
fn search_all_with_total(
    keyword: &str,
    sources: &[String],
    store: &CookieStore,
) -> (Vec<SearchServerSong>, usize) {
    let results: Mutex<Vec<SearchServerSong>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for source in sources {
            let source_trimmed = source.trim();
            if source_trimmed.is_empty() {
                continue;
            }
            // `lookupFor` 等价：未知源返回 None，调用方跳过；每次构造新 client 读取当前 cookie。
            let client = registry::for_source(source_trimmed, &store.get(source_trimmed));
            let Some(client) = client else { continue };
            let results = &results;
            let keyword = keyword.to_owned();
            let source_name = source.to_owned();
            scope.spawn(move || {
                let Ok(songs) = client.search(&keyword) else {
                    return;
                };
                if let Ok(mut guard) = results.lock() {
                    for song in songs {
                        guard.push(SearchServerSong {
                            id: song.id,
                            name: song.name,
                            artist: song.artist,
                            album: song.album,
                            duration: song.duration,
                            source: source_name.clone(),
                            cover: song.cover,
                        });
                    }
                }
            });
        }
    });
    let mut songs = results.into_inner().unwrap_or_default();
    // 先按 source 升序，再按 name 升序（Go sort.Slice 同口径）。
    songs.sort_by(|a, b| a.source.cmp(&b.source).then_with(|| a.name.cmp(&b.name)));
    let total = songs.len();
    (songs, total)
}

fn parse_query(raw: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        out.insert(percent_decode(k), percent_decode(v));
    }
    out
}

/// Go `r.URL.Query().Get` 的 URL-decode 口径：`+` 转空格、`%XX` 转字节。
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = hex(bytes[i + 1]);
                let lo = hex(bytes[i + 2]);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(h * 16 + l);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn write_json(stream: &mut TcpStream, body: &str, keep_alive: bool) {
    let connection = if keep_alive { "keep-alive" } else { "close" };
    let head = format!(
        "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: {connection}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

/// Go `http.Error(w, text, status)`：text/plain; charset=utf-8 + nosniff + 尾换行。
fn write_error(stream: &mut TcpStream, status: u16, text: &str) {
    let reason = match status {
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    };
    let body = format!("{text}\n");
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

/// 供等价性检查/单测读的契约字符串（与 Go 源码内字符串交叉印证）。
pub const CONTRACT_STRINGS: [&str; 5] = [
    "PORT:{port}",
    "search-server",
    "missing keyword",
    "missing sources",
    "/search",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_body_keys_are_sorted_like_go_json_map() {
        // Go encoding/json 对 map 按键名排序；serde_json::Map 默认 BTreeMap 同序。
        let body = serde_json::to_string(&json!({
            "keyword": "晴天", "sources": ["netease"], "songs": [], "total": 0,
        }))
        .unwrap_or_default();
        assert!(
            body.find("\"keyword\"").unwrap_or(usize::MAX) < body.find("\"songs\"").unwrap_or(0)
        );
        assert!(
            body.find("\"songs\"").unwrap_or(usize::MAX) < body.find("\"sources\"").unwrap_or(0)
        );
        assert!(
            body.find("\"sources\"").unwrap_or(usize::MAX) < body.find("\"total\"").unwrap_or(0)
        );
    }

    #[test]
    fn query_decoding_matches_go_url_values() {
        let q = parse_query("keyword=%E6%99%B4%E5%A4%A9+%E5%91%A8&sources=qq%2Cnetease");
        assert_eq!(q.get("keyword").map(String::as_str), Some("晴天 周"));
        assert_eq!(q.get("sources").map(String::as_str), Some("qq,netease"));
    }

    #[test]
    fn unknown_sources_are_skipped_and_results_are_empty_not_fabricated() {
        let store = CookieStore::default();
        // 只用未实现的源名：此断言验证「未实现=跳过、不伪造结果」，
        // 不能挂 qq —— qq 已接真协议，会联网返回真实结果。
        let (songs, total) =
            search_all_with_total("晴天", &["nope".to_owned(), "alsonope".to_owned()], &store);
        assert_eq!(total, 0);
        assert!(songs.is_empty());
    }
}
