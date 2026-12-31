//! 对齐 Go `cmd/music-dl-sidecar/commands.go`：24 个命令（23 信封 + 常驻 search-server）。
//!
//! 分派顺序、参数校验、`data` 形状、能力断言、`unsupported`/`usage` 错误与错误分类
//! 逐 case 移植；`data` 用 `serde_json::json!` 构造，空列表输出 `[]` 而非 `null`。

use serde_json::{json, Value};

use crate::contract::{self, classify, CODE_UNSUPPORTED, CODE_USAGE, ErrorDetail};
use crate::model::{limit_songs, playlists_or_empty, songs_or_empty, AudioQualityOption, Song};
use crate::providers::{capabilities, Client};
use crate::quality::{download_url_with_quality_fallback, quality_option_for};
use crate::registry;

/// `commands`：与 Go `var commands = []string{...}` 逐项同序。
pub const COMMANDS: [&str; 24] = [
    "sources", "version", "help", "qualities", "search", "resolve", "lyrics", "parse",
    "playlist-search", "playlist-songs", "playlist-parse",
    "album-search", "album-songs", "album-parse",
    "toplists", "toplist-songs", "categories", "category-playlists",
    "recommend", "user-playlists", "hot-songs", "qr-create", "qr-check",
    "search-server",
];

pub fn command_list() -> Vec<String> {
    COMMANDS.iter().map(|s| (*s).to_owned()).collect()
}

/// `options`：对应 Go `options` 的 13 个 flag 字段。
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub source: String,
    pub keyword: String,
    pub id: String,
    pub quality: String,
    pub link: String,
    pub cookie_file: String,
    pub song_json: String,
    pub key: String,
    pub category: String,
    pub limit: i64,
    pub page: i64,
    pub available: bool,
    pub show_ver: bool,
}

/// `cookieStore`：环境变量打底，`--cookie-file` 的 JSON 覆盖；参数里永远只出现路径。
#[derive(Debug, Clone, Default)]
pub struct CookieStore(std::collections::BTreeMap<String, String>);

impl CookieStore {
    pub fn load(path: &str) -> Result<Self, String> {
        let mut store = Self::default();
        for name in registry::names() {
            let key = format!("MUSIC_DL_COOKIE_{}", name.to_uppercase());
            if let Ok(value) = std::env::var(&key) {
                if !value.trim().is_empty() {
                    store.0.insert(name, value.trim().to_owned());
                }
            }
        }
        if path.trim().is_empty() {
            return Ok(store);
        }
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("read cookie file: {e}"))?;
        let values: std::collections::BTreeMap<String, String> = serde_json::from_str(&raw)
            .map_err(|e| format!("parse cookie file: {e}"))?;
        for (source, value) in values {
            let name = registry::normalize_source(&source);
            if registry::has_definition(&name) {
                store.0.insert(name, value.trim().to_owned());
            }
        }
        Ok(store)
    }

    pub fn get(&self, source: &str) -> String {
        self.0.get(&registry::normalize_source(source)).cloned().unwrap_or_default()
    }
}

pub fn detail(code: &str, message: &str, exit: i32) -> ErrorDetail {
    ErrorDetail::new(code, message, exit)
}

pub fn usage_err(message: &str) -> ErrorDetail {
    detail(CODE_USAGE, message, contract::EXIT_USAGE)
}

pub fn unsupported_err(message: &str) -> ErrorDetail {
    detail(CODE_UNSUPPORTED, message, contract::EXIT_UNSUPPORTED)
}

pub fn classified(err: &str) -> ErrorDetail {
    let (code, exit) = classify(err);
    detail(code, err, exit)
}

fn need_value(name: &str, value: &str) -> Option<ErrorDetail> {
    if value.trim().is_empty() {
        Some(usage_err(&format!("missing --{name}")))
    } else {
        None
    }
}

fn require_source(opt: &Options) -> Result<String, ErrorDetail> {
    let source = registry::normalize_source(&opt.source);
    if source.is_empty() {
        return Err(usage_err("missing --source"));
    }
    if !registry::has_definition(&source) {
        return Err(usage_err(&format!("unknown source: {source} (see sources command)")));
    }
    Ok(source)
}

fn need_client(opt: &Options, store: &CookieStore) -> Result<(String, Box<dyn Client>), ErrorDetail> {
    let source = require_source(opt)?;
    let client = registry::for_source(&source, &store.get(&source))
        .ok_or_else(|| unsupported_err(&format!("source client unavailable: {source}")))?;
    Ok((source, client))
}

/// `songFor`：优先用 --song 回填的完整 Song，否则只构造 id+source；强制覆盖 Source。
/// 与 Go `json.Unmarshal([]byte(opt.SongJSON), song)` 一致：JSON 里没出现的字段保留默认值。
pub fn song_for(opt: &Options, source: &str) -> Result<Song, ErrorDetail> {
    let mut song = Song { id: opt.id.trim().to_owned(), source: source.to_owned(), ..Song::default() };
    if !opt.song_json.trim().is_empty() {
        let value: Value = serde_json::from_str(&opt.song_json)
            .map_err(|e| usage_err(&format!("invalid --song json: {e}")))?;
        let mut base = serde_json::to_value(&song).unwrap_or(Value::Null);
        if let (Value::Object(obj), Value::Object(ref mut base_obj)) = (value, &mut base) {
            for (k, v) in obj {
                base_obj.insert(k, v);
            }
        }
        song = serde_json::from_value(base)
            .map_err(|e| usage_err(&format!("invalid --song json: {e}")))?;
        song.source = source.to_owned();
    }
    if song.id.is_empty() {
        return Err(usage_err("missing --id (or --song with id)"));
    }
    Ok(song)
}

/// `dispatch`：Go 返回 `(interface{}, *contract.ErrorDetail)` 的 Rust 等价。
pub fn dispatch(cmd: &str, opt: &Options, store: &CookieStore) -> Result<Value, ErrorDetail> {
    match cmd {
        "version" => return Ok(json!({ "version": contract::CLI_VERSION, "protocol": contract::PROTOCOL_VERSION })),
        "help" => return Ok(json!({ "commands": command_list() })),
        "sources" => return run_sources(store),
        "qr-create" | "qr-check" => return run_qr(cmd, opt),
        "qualities" => return run_qualities(opt, store),
        _ => {}
    }

    let (source, client) = need_client(opt, store)?;
    match cmd {
        "search" => {
            if let Some(bad) = need_value("keyword", &opt.keyword) { return Err(bad); }
            let songs = client.search(&opt.keyword).map_err(|e| classified(&e))?;
            Ok(json!({ "keyword": opt.keyword, "songs": limit_songs(songs_or_empty(Some(songs)), opt.limit) }))
        }
        "resolve" => run_resolve(opt, &source, client.as_ref()),
        "lyrics" => {
            let song = song_for(opt, &source)?;
            let text = client.get_lyrics(&song).map_err(|e| classified(&e))?;
            Ok(json!({ "id": song.id, "text": text }))
        }
        "parse" => {
            if let Some(bad) = need_value("link", &opt.link) { return Err(bad); }
            let song = client.parse(&opt.link).map_err(|e| classified(&e))?;
            Ok(json!({ "song": song }))
        }
        "playlist-search" => {
            if let Some(bad) = need_value("keyword", &opt.keyword) { return Err(bad); }
            let list = client.search_playlist(&opt.keyword).map_err(|e| classified(&e))?;
            Ok(json!({ "keyword": opt.keyword, "playlists": playlists_or_empty(Some(list)) }))
        }
        "playlist-songs" => {
            if let Some(bad) = need_value("id", &opt.id) { return Err(bad); }
            let songs = client.get_playlist_songs(&opt.id).map_err(|e| classified(&e))?;
            Ok(json!({ "id": opt.id, "songs": limit_songs(songs_or_empty(Some(songs)), opt.limit) }))
        }
        "playlist-parse" => {
            if let Some(bad) = need_value("link", &opt.link) { return Err(bad); }
            let (playlist, songs) = client.parse_playlist(&opt.link).map_err(|e| classified(&e))?;
            Ok(json!({ "playlist": playlist, "songs": songs_or_empty(Some(songs)) }))
        }
        "album-search" | "album-songs" | "album-parse" => {
            let Some(album) = client.album() else {
                return Err(unsupported_err(&format!("album capability is not implemented by source {source}")));
            };
            run_album(cmd, opt, album)
        }
        "toplists" | "toplist-songs" => {
            let Some(charts) = client.toplist() else {
                return Err(unsupported_err(&format!("toplist capability is not implemented by source {source}")));
            };
            run_top_list(cmd, opt, charts)
        }
        "categories" | "category-playlists" => {
            let Some(categories) = client.category() else {
                return Err(unsupported_err(&format!("category capability is not implemented by source {source}")));
            };
            run_category(cmd, opt, categories)
        }
        "recommend" => {
            let Some(recommend) = client.recommend() else {
                return Err(unsupported_err(&format!("recommend capability is not implemented by source {source}")));
            };
            let list = recommend.get_recommended_playlists().map_err(|e| classified(&e))?;
            Ok(json!({ "playlists": playlists_or_empty(Some(list)) }))
        }
        "user-playlists" => {
            let Some(user) = client.user_playlists() else {
                return Err(unsupported_err(&format!("user-playlists capability is not implemented by source {source}")));
            };
            let list = user.get_user_playlists(opt.page, opt.limit).map_err(|e| classified(&e))?;
            Ok(json!({ "playlists": playlists_or_empty(Some(list)) }))
        }
        "hot-songs" => {
            let Some(hot) = client.hot_songs() else {
                return Err(unsupported_err(&format!("hot-songs capability is not implemented by source {source}")));
            };
            let songs = hot.get_hot_songs(opt.limit).map_err(|e| classified(&e))?;
            Ok(json!({ "songs": songs_or_empty(Some(songs)) }))
        }
        _ => Err(usage_err(&format!("unknown command: {cmd} (see help command)"))),
    }
}

fn run_sources(store: &CookieStore) -> Result<Value, ErrorDetail> {
    let mut items: Vec<Value> = Vec::with_capacity(registry::SOURCES.len());
    for name in registry::names() {
        let Some(client) = registry::for_source(&name, &store.get(&name)) else { continue };
        let choice_count = registry::choices_for(&name).map(|c| c.len()).unwrap_or(0);
        items.push(json!({
            "name": name,
            "capabilities": capabilities(client.as_ref(), &name),
            "quality_options": choice_count,
        }));
    }
    Ok(json!({
        "sources": items,
        "qr_sources": registry::qr_names(),
        "protocol": contract::PROTOCOL_VERSION,
    }))
}

fn run_qr(cmd: &str, opt: &Options) -> Result<Value, ErrorDetail> {
    let source = registry::normalize_source(&opt.source);
    if source.is_empty() {
        return Err(usage_err("missing --source"));
    }
    let Some(provider) = registry::qr_provider(&source) else {
        return Err(unsupported_err(&format!(
            "qr login is not available for source {source} (see sources command)")));
    };
    if cmd == "qr-create" {
        let session = provider.qr_create().map_err(|e| classified(&e))?;
        return Ok(json!({ "session": session }));
    }
    if let Some(bad) = need_value("key", &opt.key) { return Err(bad); }
    let result = provider.qr_check(&opt.key).map_err(|e| classified(&e))?;
    Ok(json!({ "result": result }))
}

fn run_qualities(opt: &Options, store: &CookieStore) -> Result<Value, ErrorDetail> {
    let source = require_source(opt)?;
    let options: Vec<AudioQualityOption> = if opt.available {
        let client = registry::for_source(&source, &store.get(&source))
            .ok_or_else(|| unsupported_err(&format!("source client unavailable: {source}")))?;
        client.available_quality_options().map_err(|e| classified(&e))?
    } else {
        registry::choices_for(&source)
            .ok_or_else(|| unsupported_err(&format!("quality options are not declared by source {source}")))?
    };
    Ok(json!({ "options": options, "available_only": opt.available }))
}

fn run_resolve(opt: &Options, source: &str, client: &dyn Client) -> Result<Value, ErrorDetail> {
    let song = song_for(opt, source)?;
    let requested = if opt.quality.trim().is_empty() {
        "auto".to_owned()
    } else {
        opt.quality.trim().to_owned()
    };
    let url = download_url_with_quality_fallback(client, &song, &requested)
        .map_err(|e| classified(&e))?;
    let mut ext = String::new();
    let mut bitrate = 0;
    // 与 Go `runResolve` 一致：`registry.QualityOptionFor` 查表推导值，
    // 不是服务端返回的元信息；auto 或未命中时留空/0。
    if let Some(option) = quality_option_for(source, &requested) {
        ext = option.format;
        bitrate = option.bitrate;
    }
    Ok(json!({ "source": source, "id": song.id, "quality": requested, "url": url, "ext": ext, "bitrate": bitrate }))
}

fn run_album(cmd: &str, opt: &Options, album: &dyn crate::providers::AlbumProvider) -> Result<Value, ErrorDetail> {
    match cmd {
        "album-search" => {
            if let Some(bad) = need_value("keyword", &opt.keyword) { return Err(bad); }
            let list = album.search_album(&opt.keyword).map_err(|e| classified(&e))?;
            Ok(json!({ "keyword": opt.keyword, "playlists": playlists_or_empty(Some(list)) }))
        }
        "album-songs" => {
            if let Some(bad) = need_value("id", &opt.id) { return Err(bad); }
            let songs = album.get_album_songs(&opt.id).map_err(|e| classified(&e))?;
            Ok(json!({ "id": opt.id, "songs": limit_songs(songs_or_empty(Some(songs)), opt.limit) }))
        }
        _ => {
            if let Some(bad) = need_value("link", &opt.link) { return Err(bad); }
            let (playlist, songs) = album.parse_album(&opt.link).map_err(|e| classified(&e))?;
            Ok(json!({ "playlist": playlist, "songs": songs_or_empty(Some(songs)) }))
        }
    }
}

fn run_top_list(cmd: &str, opt: &Options, charts: &dyn crate::providers::TopListProvider) -> Result<Value, ErrorDetail> {
    if cmd == "toplists" {
        let list = charts.get_top_lists().map_err(|e| classified(&e))?;
        return Ok(json!({ "toplists": list }));
    }
    if let Some(bad) = need_value("id", &opt.id) { return Err(bad); }
    let songs = charts.get_top_list_songs(&opt.id).map_err(|e| classified(&e))?;
    Ok(json!({ "id": opt.id, "songs": limit_songs(songs_or_empty(Some(songs)), opt.limit) }))
}

fn run_category(cmd: &str, opt: &Options, categories: &dyn crate::providers::CategoryClient) -> Result<Value, ErrorDetail> {
    if cmd == "categories" {
        let list = categories.get_playlist_categories().map_err(|e| classified(&e))?;
        return Ok(json!({ "categories": if list.is_empty() { Vec::new() } else { list } }));
    }
    if let Some(bad) = need_value("category", &opt.category) { return Err(bad); }
    let list = categories.get_category_playlists(&opt.category, opt.page, opt.limit)
        .map_err(|e| classified(&e))?;
    Ok(json!({ "category": opt.category, "playlists": playlists_or_empty(Some(list)) }))
}

/// `commands.go` 里 `fail` 的等价：把 detail 转成 dispatch 的错误路径。
#[allow(dead_code)]
pub fn fail(d: ErrorDetail) -> Result<Value, ErrorDetail> { Err(d) }

/// 供调用侧（Rust 进程内 runner）与 CLI 共用：完整执行一条命令并返回信封。
/// 信封 `source` 与 Go `main.go` 一致用**原始** `opt.Source`（`contract.Ok(cmd, opt.Source, data)`），
/// 不归一化；dispatch 内部才经 `require_source` 归一化后做路由。
pub fn execute(cmd: &str, opt: &Options, store: &CookieStore) -> crate::contract::Envelope {
    match dispatch(cmd, opt, store) {
        Ok(data) => contract::ok(cmd, &opt.source, data),
        Err(d) => contract::Envelope {
            ok: false,
            command: cmd.to_owned(),
            source: opt.source.clone(),
            data: Value::Null,
            error: Some(d),
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn opt(source: &str) -> Options {
        Options { page: 1, source: source.to_owned(), ..Options::default() }
    }

    #[test]
    fn command_list_matches_go_24_commands() {
        assert_eq!(COMMANDS.len(), 24);
        assert_eq!(command_list()[0], "sources");
        assert_eq!(command_list()[23], "search-server");
    }

    #[test]
    fn version_help_sources_are_envelope_commands() {
        let store = CookieStore::default();
        let v = dispatch("version", &opt(""), &store).unwrap_or_default();
        assert_eq!(v["version"], "0.1.0");
        assert_eq!(v["protocol"], 1);
        let h = dispatch("help", &opt(""), &store).unwrap_or_default();
        assert_eq!(h["commands"].as_array().map(Vec::len), Some(24));
        let s = dispatch("sources", &opt(""), &store).unwrap_or_default();
        assert_eq!(s["sources"].as_array().map(Vec::len), Some(7));
        assert_eq!(s["qr_sources"].as_array().map(Vec::len), Some(5));
    }

    #[test]
    fn usage_errors_before_network() {
        let store = CookieStore::default();
        assert_eq!(dispatch("search", &opt("soda"), &store).unwrap_err().exit, 2);
        assert_eq!(dispatch("search", &opt("netease"), &store).unwrap_err().message, "missing --keyword");
        assert_eq!(dispatch("unknown", &opt("netease"), &store).unwrap_err().exit, 2);
    }

    #[test]
    fn unsupported_capability_is_exit_6() {
        let store = CookieStore::default();
        let d = dispatch("album-search", &opt("bilibili"), &store).unwrap_err();
        assert_eq!(d.code, CODE_UNSUPPORTED);
        assert_eq!(d.exit, 6);
        let d = dispatch("recommend", &opt("migu"), &store).unwrap_err();
        assert_eq!(d.code, CODE_UNSUPPORTED);
    }

    #[test]
    fn qualities_is_table_lookup_only() {
        let store = CookieStore::default();
        let d = dispatch("qualities", &opt("netease"), &store).unwrap_or_default();
        assert_eq!(d["available_only"], false);
        assert!(d["options"].as_array().map(Vec::len).unwrap_or(0) > 0);
    }

    #[test]
    fn song_for_forces_source_and_merges_json() {
        let o = Options { song_json: r#"{"id":"j1","name":"晴天","artist":"周杰伦"}"#.to_owned(), ..opt("qq") };
        let s = song_for(&o, "qq").unwrap();
        assert_eq!(s.name, "晴天");
        assert_eq!(s.source, "qq");
        assert_eq!(s.id, "j1");
        let o2 = Options { id: "flag-id".to_owned(), song_json: r#"{"name":"晴天"}"#.to_owned(), ..opt("qq") };
        let s2 = song_for(&o2, "qq").unwrap();
        assert_eq!(s2.id, "flag-id", "JSON 未带 id 时保留 opt.id 默认值");
        assert_eq!(song_for(&opt("qq"), "qq").unwrap_err().message, "missing --id (or --song with id)");
    }

    #[test]
    fn envelope_source_echoes_raw_opt_source_like_go() {
        let store = CookieStore::default();
        let o = Options { source: "  NeTeAsE ".to_owned(), ..opt("") };
        let env = execute("help", &o, &store);
        assert_eq!(env.source, "  NeTeAsE ", "Go main.go 用 contract.Ok(cmd, opt.Source, data)");
    }

    #[test]
    fn classified_maps_generic_network_error() {
        let d = classified("connection refused");
        assert_eq!(d.code, contract::CODE_GENERIC);
        assert_eq!(d.exit, 3);
    }
}
