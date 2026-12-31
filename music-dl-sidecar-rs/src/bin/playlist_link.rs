//! 对齐 Go `cmd/playlist-link/main.go`：7 源歌单链接解析工具（独立 CLI）。
//!
//! 三个子命令 sources / detect / parse，`--json` 时走统一信封，文本输出逐格式对齐；
//! 识别层复用 `linkrules`（与 Go 同规则），内容层经 `registry::for_source` 的 ParsePlaylist。

use std::collections::BTreeMap;
use std::io::Write;

use serde::Serialize;
use serde_json::{json, Value};

use music_dl_sidecar_rs::contract::{self, ErrorDetail};
use music_dl_sidecar_rs::linkrules::{self, Match};
use music_dl_sidecar_rs::model::{Playlist, Song};
use music_dl_sidecar_rs::registry;

const VERSION: &str = "1.0.0";

#[derive(Debug, Default)]
struct Args {
    command: String,
    args: Vec<String>,
    as_json: bool,
    dedup: bool,
    source: String,
    cookie_file: String,
}

fn usage() -> String {
    format!(r#"playlist-link {VERSION} — 7 源歌单链接解析工具

用法：
  playlist-link sources [--json]
  playlist-link detect [--json] <链接或分享文案>...
  playlist-link parse  [--json|--text] [--dedup] [--source KEY]
                       [--cookie-file PATH] <链接或分享文案>...

  detect  纯离线：识别音源 / 类型 / ID / canonical 链接，不发任何网络请求
  parse   识别后调 music-lib 的 ParsePlaylist 拉歌单内容（需网络）
  sources 列出 7 源规则、证据与能力限制

Cookie 只走 --cookie-file 指向的 JSON 或 MUSIC_DL_COOKIE_<SOURCE> 环境变量，
参数里不出现明文值（与 docs/CONTRACT.md 一致）。退出码沿用 sidecar 的 2/3/4/5/6。"#)
}

fn detail(code: &str, message: &str, exit: i32) -> ErrorDetail {
    ErrorDetail::new(code, message, exit)
}

/// Go `parseArgs`：手写 flag 解析，命令名必须是第一个参数。
fn parse_args(argv: &[String]) -> Result<Args, ErrorDetail> {
    let mut o = Args::default();
    if argv.is_empty() {
        return Err(detail(contract::CODE_USAGE, "missing command (sources/detect/parse)", contract::EXIT_USAGE));
    }
    o.command = argv[0].clone();
    let mut i = 1usize;
    while i < argv.len() {
        let a = &argv[i];
        match a.as_str() {
            "--json" => o.as_json = true,
            "--text" => o.as_json = false,
            "--dedup" => o.dedup = true,
            "--source" | "--cookie-file" => {
                i += 1;
                if i >= argv.len() {
                    return Err(detail(contract::CODE_USAGE, &format!("missing value for {a}"), contract::EXIT_USAGE));
                }
                if a == "--source" {
                    o.source = argv[i].trim().to_lowercase();
                } else {
                    o.cookie_file = argv[i].clone();
                }
            }
            _ if a.starts_with("--") => {
                return Err(detail(contract::CODE_USAGE, &format!("unknown flag: {a}"), contract::EXIT_USAGE));
            }
            _ => o.args.push(a.clone()),
        }
        i += 1;
    }
    if o.command != "sources" && o.args.is_empty() {
        return Err(detail(contract::CODE_USAGE, "missing link", contract::EXIT_USAGE));
    }
    if !matches!(o.command.as_str(), "sources" | "detect" | "parse") {
        return Err(detail(contract::CODE_USAGE, &format!("unknown command: {}", o.command), contract::EXIT_USAGE));
    }
    Ok(o)
}

/// 与 Go `loadCookies` 一致：先读 cookie 文件，再由环境变量覆盖（注意与 sidecar CLI 相反）。
fn load_cookies(path: &str) -> Result<BTreeMap<String, String>, ErrorDetail> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    if !path.is_empty() {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| detail(contract::CODE_USAGE, &format!("cookie file read failed: {e}"), contract::EXIT_USAGE))?;
        out = serde_json::from_str(&raw)
            .map_err(|e| detail(contract::CODE_USAGE, &format!("cookie file json failed: {e}"), contract::EXIT_USAGE))?;
    }
    for r in linkrules::rules() {
        let key = format!("MUSIC_DL_COOKIE_{}", r.source.to_uppercase());
        if let Ok(v) = std::env::var(&key) {
            if !v.is_empty() {
                out.insert(r.source.to_owned(), v);
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- sources

#[derive(Debug, Serialize)]
struct SourceRow {
    source: String,
    label: String,
    #[serde(rename = "hostHints")] host_hints: Vec<String>,
    patterns: Vec<String>,
    evidence: String,
    note: String,
    #[serde(rename = "bareIdAllowed")] bare_id: bool,
}

fn source_rows() -> Vec<SourceRow> {
    linkrules::rules().iter().map(|r| SourceRow {
        source: r.source.to_owned(),
        label: r.label.to_owned(),
        host_hints: r.host_hints.iter().map(|h| (*h).to_owned()).collect(),
        patterns: r.pattern_strings(),
        evidence: r.evidence.to_owned(),
        note: r.note.to_owned(),
        bare_id: linkrules::is_bare_id_source(r.source),
    }).collect()
}

fn run_sources(o: &Args) -> i32 {
    let rows = source_rows();
    if o.as_json {
        print!("{}", contract::write(&contract::ok("sources", "", json!({
            "version": VERSION, "count": rows.len(), "sources": rows,
        }))));
        return contract::EXIT_OK;
    }
    println!("7 源歌单链接规则（{VERSION}）");
    for r in &rows {
        println!("\n{} / {}\n  域名: {}\n  模式:", r.source, r.label, r.host_hints.join(", "));
        for p in &r.patterns {
            println!("    {p}");
        }
        println!("  裸 id: {}\n  证据: {}\n  限制: {}", r.bare_id, r.evidence, r.note);
    }
    contract::EXIT_OK
}

// ---------------------------------------------------------------- detect

#[derive(Debug, Serialize)]
struct DetectRow {
    input: String,
    ok: bool,
    #[serde(rename = "match")] m: Match,
    #[serde(skip_serializing_if = "str::is_empty")] reason: String,
}

fn resolve(o: &Args, input: &str) -> (Match, Option<ErrorDetail>) {
    let (mut m, mut reason) = linkrules::detect(input);
    if m.matched_by == "bare-id-ambiguous" && !o.source.is_empty() {
        let (m2, r2) = linkrules::with_source(m, &o.source);
        m = m2;
        reason = r2;
    }
    if !o.source.is_empty() && !m.source.is_empty() && m.source != o.source {
        let err = detail(contract::CODE_USAGE,
            &format!("--source {} 与链接识别出的 {} 不一致，请去掉 --source", o.source, m.source),
            contract::EXIT_USAGE);
        return (m, Some(err));
    }
    if !reason.is_empty() {
        return (m, Some(detail(contract::CODE_USAGE, &reason, contract::EXIT_USAGE)));
    }
    (m, None)
}

fn run_detect(o: &Args) -> i32 {
    let mut rows: Vec<DetectRow> = Vec::with_capacity(o.args.len());
    let mut first_bad: Option<ErrorDetail> = None;
    for input in &o.args {
        let (m, bad) = resolve(o, input);
        let mut row = DetectRow { input: input.clone(), ok: bad.is_none(), m, reason: String::new() };
        if let Some(d) = bad {
            row.reason = d.message.clone();
            if first_bad.is_none() { first_bad = Some(d); }
        }
        rows.push(row);
    }
    if o.as_json {
        // Go：逐条状态在 results 里，不伪造整体成功，exit 0。
        print!("{}", contract::write(&contract::ok("detect", "", json!({ "results": rows }))));
        return contract::EXIT_OK;
    }
    for r in &rows {
        if !r.ok {
            println!("FAIL  {} → {}", r.input, r.reason);
            continue;
        }
        println!("{} {} id={} canonical={}",
            pad(&r.m.source, 10), pad(r.m.kind.as_str(), 9),
            pad(&r.m.id, 20), r.m.canonical);
    }
    first_bad.map(|d| d.exit).unwrap_or(contract::EXIT_OK)
}

// ---------------------------------------------------------------- parse

#[derive(Debug, Serialize)]
struct ParsedRow {
    input: String,
    ok: bool,
    #[serde(rename = "match")] m: Match,
    #[serde(skip_serializing_if = "Option::is_none")] playlist: Option<Playlist>,
    #[serde(skip_serializing_if = "Vec::is_empty")] songs: Vec<Song>,
    #[serde(skip_serializing_if = "str::is_empty")] reason: String,
}

fn song_line(s: &Song) -> String {
    let name = s.name.trim();
    let artist = s.artist.trim();
    if artist.is_empty() { name.to_owned() } else { format!("{name} - {artist}") }
}

fn run_parse(o: &Args) -> i32 {
    let cookies = match load_cookies(&o.cookie_file) {
        Ok(c) => c,
        Err(d) => return emit_err("parse", d),
    };
    let mut rows: Vec<ParsedRow> = Vec::with_capacity(o.args.len());
    let mut first_bad: Option<ErrorDetail> = None;
    for input in &o.args {
        let (m, err) = resolve(o, input);
        let mut row = ParsedRow {
            input: input.clone(), ok: false, m: m.clone(),
            playlist: None, songs: Vec::new(), reason: String::new(),
        };
        if let Some(d) = err {
            row.reason = d.message.clone();
            if first_bad.is_none() { first_bad = Some(d); }
            rows.push(row);
            continue;
        }
        let cookie = cookies.get(&m.source).cloned().unwrap_or_default();
        let Some(client) = registry::for_source(&m.source, &cookie) else {
            row.reason = format!("音源客户端不可用：{}", m.source);
            if first_bad.is_none() {
                first_bad = Some(detail(contract::CODE_UNSUPPORTED, &row.reason, contract::EXIT_UNSUPPORTED));
            }
            rows.push(row);
            continue;
        };
        // 关键：传原始链接而不是 canonical（与 Go 注释一致）。
        match client.parse_playlist(&m.original) {
            Ok((playlist, songs)) => {
                row.ok = true;
                row.playlist = Some(playlist);
                row.songs = songs;
            }
            Err(e) => {
                let (code, exit) = contract::classify(&e);
                row.reason = e.clone();
                if first_bad.is_none() { first_bad = Some(detail(code, &e, exit)); }
            }
        }
        rows.push(row);
    }
    if o.as_json {
        print!("{}", contract::write(&contract::ok("parse", "", json!({ "results": rows }))));
        return contract::EXIT_OK;
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut total = 0usize;
    let mut unique = 0usize;
    for r in &rows {
        if !r.ok {
            eprintln!("FAIL  {} → {}", r.input, r.reason);
            continue;
        }
        for s in &r.songs {
            total += 1;
            let key = format!("{}|{}", s.name.trim().to_lowercase(), s.artist.trim().to_lowercase());
            if o.dedup && seen.contains(&key) { continue; }
            seen.insert(key);
            unique += 1;
            println!("{}", song_line(s));
        }
    }
    if o.dedup {
        eprintln!("共 {total} 首，去重后 {unique} 首");
    }
    first_bad.map(|d| d.exit).unwrap_or(contract::EXIT_OK)
}

fn emit_err(command: &str, d: ErrorDetail) -> i32 {
    print!("{}", contract::write(&contract::Envelope {
        ok: false,
        command: command.to_owned(),
        source: String::new(),
        data: Value::Null,
        error: Some(d.clone()),
    }));
    d.exit
}

/// Go `fmt.Printf("%-10s", s)` 等价：按字符数补空格。
fn pad(s: &str, width: usize) -> String {
    let len = s.chars().count();
    if len >= width { s.to_owned() } else { format!("{s}{}", " ".repeat(width - len)) }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match parse_args(&args) {
        Ok(o) => o,
        Err(d) => {
            eprintln!("{}", usage());
            std::process::exit(emit_err("playlist-link", d));
        }
    };
    let code = match o.command.as_str() {
        "sources" => run_sources(&o),
        "detect" => run_detect(&o),
        "parse" => run_parse(&o),
        _ => contract::EXIT_USAGE,
    };
    let _ = std::io::stdout().flush();
    std::process::exit(code);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_rejects_unknown_flags_and_commands() {
        assert!(parse_args(&["detect".into(), "--nope".into()]).is_err());
        assert!(parse_args(&["nope".into(), "x".into()]).is_err());
        assert!(parse_args(&["detect".into()]).is_err());
    }

    #[test]
    fn source_rows_cover_seven_sources() {
        assert_eq!(source_rows().len(), 7);
        assert!(!source_rows()[0].patterns.is_empty());
    }

    #[test]
    fn detect_offline_is_deterministic() {
        let o = Args { command: "detect".into(), as_json: true, args: vec!["https://y.qq.com/n/ryqq/playlist/7788".into()], ..Args::default() };
        let (m, bad) = resolve(&o, &o.args[0]);
        assert!(bad.is_none());
        assert_eq!(m.source, "qq");
        assert_eq!(m.canonical, "https://y.qq.com/n/ryqq/playlist/7788");
    }

    #[test]
    fn pad_matches_printf_width() {
        assert_eq!(pad("qq", 10), "qq        ");
        assert_eq!(pad("abcdefghijkl", 10), "abcdefghijkl");
    }
}
