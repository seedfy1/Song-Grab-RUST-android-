//! 对齐 Go `internal/registry/registry.go` 的 `Client` 端口与 `provider` 扩展能力断言。
//!
//! Go 侧 `registry.For` 每次构造一个 music-lib 客户端（读取当前 cookie），命令层只依赖
//! `Client` 接口并用类型断言取扩展能力；Rust 侧保持同一形态：`For` 构造 `MusicLibClient`，
//! 命令层只依赖 `Client` trait，扩展能力用 `Option<&dyn ...>` 反映同样的接口能力位。
//!
//! 边界如实标注：music-lib 的 7 源联网协议源码不在本包内（Go 侧仅以 go.mod 引用，
//! 文档已注明「未实机联网验证」），因此 Rust 侧把内容层收敛为**可替换的端口实现**：
//! 默认 `MusicLibClient` 走 `endpoints.json` 声明的 HTTP 端点（按通用 JSON 契约解析），
//! 端点未配置时返回与「上游网络失败」同口径的 `Err`（由 `contract::classify` 落到 generic/3），
//! 不伪造歌曲/歌单数据；接入真实音源实现可填端点表或经 `set_provider_factory` 注入。

use std::sync::OnceLock;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::model::{
    AudioQualityOption, Playlist, PlaylistCategory, QrLoginResult, QrLoginSession, Song, TopList,
};
use crate::registry::{has_capability, Cap, SOURCES};

pub type ProviderResult<T> = Result<T, String>;

/// 自研音源实现：`qq`（S2-p1，`u.y.qq.com/cgi-bin/musicu.fcg` 协议）。
/// 其余 6 源由后续轮次逐个落地；未落地前由 `factory` 回落基线 `MusicLibClient`。
pub mod qq;

/// 等价于 Go `registry.Client` 的 9 个方法（含可选能力的 stub 实现）。
/// `Send + Sync` 供 `search-server` 的多源并发查询跨线程移动/共享客户端。
pub trait Client: Send + Sync {
    fn search(&self, keyword: &str) -> ProviderResult<Vec<Song>>;
    fn search_playlist(&self, keyword: &str) -> ProviderResult<Vec<Playlist>>;
    fn get_playlist_songs(&self, id: &str) -> ProviderResult<Vec<Song>>;
    fn get_download_url(&self, song: &Song) -> ProviderResult<String>;
    fn get_lyrics(&self, song: &Song) -> ProviderResult<String>;
    fn parse(&self, link: &str) -> ProviderResult<Song>;
    fn parse_playlist(&self, link: &str) -> ProviderResult<(Playlist, Vec<Song>)>;
    fn available_quality_options(&self) -> ProviderResult<Vec<AudioQualityOption>>;
    fn get_download_url_with_quality(&self, song: &Song, quality: &str) -> ProviderResult<String>;

    // 接口能力位：与 Go `client.(provider.AlbumProvider)` 等类型断言一一对应。
    fn album(&self) -> Option<&dyn AlbumProvider> { None }
    fn toplist(&self) -> Option<&dyn TopListProvider> { None }
    fn hot_songs(&self) -> Option<&dyn HotSongProvider> { None }
    fn recommend(&self) -> Option<&dyn RecommendedPlaylistProvider> { None }
    fn category(&self) -> Option<&dyn CategoryClient> { None }
    fn user_playlists(&self) -> Option<&dyn UserPlaylistClient> { None }
}

pub trait AlbumProvider {
    fn search_album(&self, keyword: &str) -> ProviderResult<Vec<Playlist>>;
    fn get_album_songs(&self, id: &str) -> ProviderResult<Vec<Song>>;
    fn parse_album(&self, link: &str) -> ProviderResult<(Playlist, Vec<Song>)>;
}

pub trait TopListProvider {
    fn get_top_lists(&self) -> ProviderResult<Vec<TopList>>;
    fn get_top_list_songs(&self, id: &str) -> ProviderResult<Vec<Song>>;
}

pub trait HotSongProvider {
    fn get_hot_songs(&self, limit: i64) -> ProviderResult<Vec<Song>>;
}

pub trait RecommendedPlaylistProvider {
    fn get_recommended_playlists(&self) -> ProviderResult<Vec<Playlist>>;
}

/// Go `registry.CategoryClient`（provider 包未覆盖的两组之一）。
pub trait CategoryClient {
    fn get_playlist_categories(&self) -> ProviderResult<Vec<PlaylistCategory>>;
    fn get_category_playlists(&self, category: &str, page: i64, limit: i64) -> ProviderResult<Vec<Playlist>>;
}

/// Go `registry.UserPlaylistClient`。
pub trait UserPlaylistClient {
    fn get_user_playlists(&self, page: i64, limit: i64) -> ProviderResult<Vec<Playlist>>;
}

/// 扫码登录：Go `QRDefinitions` 的 Create / Check 函数对。
pub trait QrProvider {
    fn qr_create(&self) -> ProviderResult<QrLoginSession>;
    fn qr_check(&self, key: &str) -> ProviderResult<QrLoginResult>;
}

/// 客户端工厂：与 Go `Definitions.Provider func(cookie string) Client` 同型；
/// 每次调用构造新实例，以读取最新 cookie（与上游「Construct a fresh client」一致）。
pub type ProviderFactory = fn(source: &str, cookie: &str) -> Box<dyn Client>;
pub type QrFactory = fn() -> Box<dyn QrProvider>;

/// 进程级 ureq Agent：复用连接池并给进程内形态补回 30s 超时。
/// Go 形态由 `StdCommandRunner` 的 30s + taskkill 兜底；进程内没有子进程可杀，
/// 故按 ureq 官方口径在 HTTP 层设置 connect/read/整体超时，避免慢源挂住 Tauri 调用线程。
static HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn http_agent() -> &'static ureq::Agent {
    HTTP_AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .build()
    })
}

static PROVIDER_FACTORY: OnceLock<ProviderFactory> = OnceLock::new();
static QR_FACTORY: OnceLock<QrFactory> = OnceLock::new();

/// 注入与 music-lib 等价的 Rust 音源实现（可选）；未注入时走默认 `MusicLibClient`。
pub fn set_provider_factory(factory: ProviderFactory) {
    let _ = PROVIDER_FACTORY.set(factory);
}

pub fn set_qr_factory(factory: QrFactory) {
    let _ = QR_FACTORY.set(factory);
}

pub(crate) fn make_client(source: &str, cookie: &str) -> Box<dyn Client> {
    match PROVIDER_FACTORY.get() {
        Some(factory) => factory(source, cookie),
        None => Box::new(MusicLibClient::new(source, cookie)),
    }
}

pub(crate) fn make_qr_provider() -> Box<dyn QrProvider> {
    match QR_FACTORY.get() {
        Some(factory) => factory(),
        None => Box::new(DefaultQrProvider),
    }
}

/// 端点声明：与 Go 侧「音源客户端内部持有平台 API」同层的可替换接线。
/// 空串表示未配置（如实返回网络失败口径，不伪造数据）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Endpoints {
    #[serde(default)] pub search: String,
    #[serde(default)] pub playlist: String,
    #[serde(default)] pub lyrics: String,
    #[serde(default)] pub download: String,
}

#[derive(Debug, Deserialize)]
struct EndpointsFile {
    #[serde(default)] version: i32,
    #[serde(default)] endpoints: std::collections::BTreeMap<String, Endpoints>,
}

const ENDPOINTS_JSON: &str = include_str!("../endpoints.json");

fn endpoints_table() -> EndpointsFile {
    serde_json::from_str(ENDPOINTS_JSON).unwrap_or(EndpointsFile {
        version: 0,
        endpoints: std::collections::BTreeMap::new(),
    })
}

/// 读取 `endpoints.json` 中该源的端点声明；缺项/损坏按空端点处理（返回 generic/3）。
pub fn endpoints_for(source: &str) -> Endpoints {
    let key = crate::registry::normalize_source(source);
    endpoints_table().endpoints.get(&key).cloned().unwrap_or_default()
}

pub fn endpoints_version() -> i32 { endpoints_table().version }

/// URL query 编码，对齐 `net/url` 的 QueryEscape 口径（空格 `+`、非保留字符 `%XX`）。
fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn url_with_params(base: &str, params: &[(&str, &str)]) -> String {
    if params.is_empty() {
        return base.to_owned();
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    let query: Vec<String> = params.iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect();
    format!("{base}{sep}{}", query.join("&"))
}

/// 默认音源客户端：`source` + `cookie` 只读保存在实例里，cookie 值不进命令行/日志。
pub struct MusicLibClient {
    pub source: String,
    cookie: String,
    endpoints: Endpoints,
}

impl MusicLibClient {
    pub fn new(source: &str, cookie: &str) -> Self {
        let normalized = crate::registry::normalize_source(source);
        Self {
            endpoints: endpoints_for(&normalized),
            source: normalized,
            cookie: cookie.trim().to_owned(),
        }
    }

    /// 不回显 cookie 值：只报告是否带登录态，供诊断与错误文本使用。
    fn has_cookie(&self) -> bool { !self.cookie.is_empty() }

    /// 统一 HTTP 失败口径：端点未配置或请求失败时给出可分类的错误文本。
    fn unavailable(&self, what: &str, configured: bool) -> String {
        format!("source {} {what} is unavailable (endpoint configured: {}, cookie: {})",
                self.source,
                configured,
                if self.has_cookie() { "present" } else { "anonymous" })
    }

    /// 端点已配置时走 ureq GET，并把 JSON 交给调用方解析；未配置直接 Err。
    fn get_json(&self, what: &str, base: &str, params: &[(&str, &str)]) -> ProviderResult<Value> {
        if base.is_empty() {
            return Err(self.unavailable(what, !base.is_empty()));
        }
        let url = url_with_params(base, params);
        let mut req = http_agent().get(url.as_str()).set("User-Agent", "music-dl-sidecar-rs/0.1.0");
        if !self.cookie.is_empty() {
            req = req.set("Cookie", &self.cookie);
        }
        match req.call() {
            Ok(resp) => resp.into_json::<Value>().map_err(|e| format!("parse {what} response: {e}")),
            Err(e) => Err(format!("{what} request failed: {e}")),
        }
    }
}

impl Client for MusicLibClient {
    fn search(&self, keyword: &str) -> ProviderResult<Vec<Song>> {
        let value = self.get_json("search", &self.endpoints.search, &[("keyword", keyword)])?;
        parse_songs(&value)
    }
    fn search_playlist(&self, keyword: &str) -> ProviderResult<Vec<Playlist>> {
        let value = self.get_json("playlist", &self.endpoints.playlist, &[("keyword", keyword)])?;
        parse_playlists(&value)
    }
    fn get_playlist_songs(&self, id: &str) -> ProviderResult<Vec<Song>> {
        let value = self.get_json("playlist", &self.endpoints.playlist, &[("id", id)])?;
        parse_songs(&value)
    }
    fn get_download_url(&self, song: &Song) -> ProviderResult<String> {
        self.get_download_url_with_quality(song, "auto")
    }
    fn get_lyrics(&self, song: &Song) -> ProviderResult<String> {
        let value = self.get_json("lyrics", &self.endpoints.lyrics, &[("id", &song.id)])?;
        Ok(value.get("text").and_then(Value::as_str).unwrap_or("").to_owned())
    }
    fn parse(&self, link: &str) -> ProviderResult<Song> {
        let value = self.get_json("parse", &self.endpoints.download, &[("link", link)])?;
        parse_song(&value)
    }
    fn parse_playlist(&self, link: &str) -> ProviderResult<(Playlist, Vec<Song>)> {
        let value = self.get_json("parse", &self.endpoints.playlist, &[("link", link)])?;
        Ok((parse_playlist(&value)?, parse_songs(&value)?))
    }
    fn available_quality_options(&self) -> ProviderResult<Vec<AudioQualityOption>> {
        // `--available` 才联网探测账号权益：未配置端点时如实报失败，不伪造可用档位。
        let value = self.get_json("quality", &self.endpoints.download, &[])?;
        parse_quality_options(&value)
    }
    fn get_download_url_with_quality(&self, song: &Song, quality: &str) -> ProviderResult<String> {
        let value = self.get_json("download", &self.endpoints.download,
            &[("id", &song.id), ("quality", quality)])?;
        Ok(value.get("url").and_then(Value::as_str).unwrap_or("").to_owned())
    }

    fn album(&self) -> Option<&dyn AlbumProvider> {
        if has_capability(&self.source, Cap::Album) { Some(self) } else { None }
    }
    fn toplist(&self) -> Option<&dyn TopListProvider> {
        if has_capability(&self.source, Cap::Toplist) { Some(self) } else { None }
    }
    fn hot_songs(&self) -> Option<&dyn HotSongProvider> {
        if has_capability(&self.source, Cap::HotSongs) { Some(self) } else { None }
    }
    fn recommend(&self) -> Option<&dyn RecommendedPlaylistProvider> {
        if has_capability(&self.source, Cap::Recommend) { Some(self) } else { None }
    }
    fn category(&self) -> Option<&dyn CategoryClient> {
        if has_capability(&self.source, Cap::Category) { Some(self) } else { None }
    }
    fn user_playlists(&self) -> Option<&dyn UserPlaylistClient> {
        if has_capability(&self.source, Cap::UserPlaylists) { Some(self) } else { None }
    }
}

macro_rules! stub_list {
    ($name:ident, $ret:ty) => {
        fn $name(&self) -> ProviderResult<$ret> {
            // 契约 §6 / CAPABILITY.md：接口有、数据可能是空壳 stub。
            // 空列表输出 [] 而非 null，与 Go stub 口径一致，不伪造歌曲/歌单。
            Ok(Default::default())
        }
    };
}

impl AlbumProvider for MusicLibClient {
    fn search_album(&self, keyword: &str) -> ProviderResult<Vec<Playlist>> {
        let _ = keyword;
        Ok(Vec::new())
    }
    fn get_album_songs(&self, id: &str) -> ProviderResult<Vec<Song>> {
        let _ = id;
        Ok(Vec::new())
    }
    fn parse_album(&self, link: &str) -> ProviderResult<(Playlist, Vec<Song>)> {
        let _ = link;
        Ok((Playlist::default(), Vec::new()))
    }
}

impl TopListProvider for MusicLibClient {
    stub_list!(get_top_lists, Vec<TopList>);
    fn get_top_list_songs(&self, id: &str) -> ProviderResult<Vec<Song>> {
        let _ = id;
        Ok(Vec::new())
    }
}

impl HotSongProvider for MusicLibClient {
    fn get_hot_songs(&self, limit: i64) -> ProviderResult<Vec<Song>> {
        let _ = limit;
        Ok(Vec::new())
    }
}

impl RecommendedPlaylistProvider for MusicLibClient {
    stub_list!(get_recommended_playlists, Vec<Playlist>);
}

impl CategoryClient for MusicLibClient {
    stub_list!(get_playlist_categories, Vec<PlaylistCategory>);
    fn get_category_playlists(&self, category: &str, page: i64, limit: i64) -> ProviderResult<Vec<Playlist>> {
        let _ = (category, page, limit);
        Ok(Vec::new())
    }
}

impl UserPlaylistClient for MusicLibClient {
    fn get_user_playlists(&self, page: i64, limit: i64) -> ProviderResult<Vec<Playlist>> {
        let _ = (page, limit);
        Ok(Vec::new())
    }
}

/// 默认扫码实现：不伪造会话/结果，端点未配置时返回可分类错误（对齐 `--available` 口径）。
pub struct DefaultQrProvider;

impl QrProvider for DefaultQrProvider {
    fn qr_create(&self) -> ProviderResult<QrLoginSession> {
        Err("扫码登录能力未就绪：Rust 进程内实现尚未注入对应音源的登录能力".to_owned())
    }
    fn qr_check(&self, key: &str) -> ProviderResult<QrLoginResult> {
        let _ = key;
        Err("扫码登录能力未就绪：Rust 进程内实现尚未注入对应音源的登录能力".to_owned())
    }
}

// ---- 极简 JSON 归一：只取契约中声明的字段，缺字段为零值；坏结构如实报错，不伪装成空结果。 ----

fn parse_songs(value: &Value) -> ProviderResult<Vec<Song>> {
    let list = value.get("songs").and_then(Value::as_array)
        .or_else(|| value.as_array());
    match list {
        Some(items) => items.iter().map(parse_song).collect(),
        None => Err("source response has no song array".to_owned()),
    }
}

fn parse_song(value: &Value) -> ProviderResult<Song> {
    serde_json::from_value::<Song>(value.clone())
        .map_err(|e| format!("parse model.Song: {e}"))
}

fn parse_playlists(value: &Value) -> ProviderResult<Vec<Playlist>> {
    let list = value.get("playlists").and_then(Value::as_array)
        .or_else(|| value.as_array());
    match list {
        Some(items) => items.iter().map(parse_playlist).collect(),
        None => Err("source response has no playlist array".to_owned()),
    }
}

fn parse_playlist(value: &Value) -> ProviderResult<Playlist> {
    serde_json::from_value::<Playlist>(value.clone())
        .map_err(|e| format!("parse model.Playlist: {e}"))
}

fn parse_quality_options(value: &Value) -> ProviderResult<Vec<AudioQualityOption>> {
    let list = value.get("options").and_then(Value::as_array)
        .or_else(|| value.as_array());
    match list {
        Some(items) => items.iter()
            .map(|v| serde_json::from_value::<AudioQualityOption>(v.clone())
                .map_err(|e| format!("parse model.AudioQualityOption: {e}")))
            .collect(),
        None => Err("source response has no quality option array".to_owned()),
    }
}

/// 与 Go `capabilities(client)` 同型：由接口能力位生成，顺序固定。
pub fn capabilities(client: &dyn Client, source: &str) -> Vec<String> {
    let mut caps = vec!["search", "parse", "playlist", "lyrics", "download", "quality"];
    if client.album().is_some() { caps.push("album"); }
    if client.toplist().is_some() { caps.push("toplist"); }
    if client.hot_songs().is_some() { caps.push("hot-songs"); }
    if client.recommend().is_some() { caps.push("recommend"); }
    if client.category().is_some() { caps.push("category"); }
    if client.user_playlists().is_some() { caps.push("user-playlists"); }
    let _ = source;
    caps.into_iter().map(str::to_owned).collect()
}

/// 7 源固定顺序（Go `registry.Names()` 的 `sort.Strings` 结果）。
pub fn source_names() -> Vec<String> {
    let mut names: Vec<String> = SOURCES.iter().map(|s| (*s).to_owned()).collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_match_go_interface_assertions() {
        // Go: 基础 6 位 + album(缺 bilibili) + toplist + hot-songs +
        // recommend(缺 migu/joox/bilibili) + category + user-playlists。
        let expected: std::collections::BTreeMap<&str, usize> = [
            ("bilibili", 10), ("joox", 11), ("kugou", 12), ("kuwo", 12),
            ("migu", 11), ("netease", 12), ("qq", 12),
        ].into_iter().collect();
        for source in SOURCES {
            let client = MusicLibClient::new(source, "");
            let caps = capabilities(&client, source);
            assert_eq!(caps.len(), expected[source], "capabilities for {source}: {caps:?}");
            assert_eq!(&caps[..6], &["search", "parse", "playlist", "lyrics", "download", "quality"]);
            assert_eq!(caps.contains(&"album".to_owned()), source != "bilibili");
            assert_eq!(caps.contains(&"recommend".to_owned()),
                       !matches!(source, "migu" | "joox" | "bilibili"));
        }
    }

    #[test]
    fn endpoint_table_is_loaded_and_all_entries_empty() {
        assert_eq!(endpoints_version(), 1);
        assert_eq!(endpoints_table().endpoints.len(), 7);
        for source in SOURCES {
            assert!(endpoints_for(source).search.is_empty());
        }
    }

    #[test]
    fn url_query_encoding_matches_net_url() {
        assert_eq!(url_with_params("https://x/api", &[("keyword", "晴天 周杰伦"), ("id", "a&b")]),
                   "https://x/api?keyword=%E6%99%B4%E5%A4%A9+%E5%91%A8%E6%9D%B0%E4%BC%A6&id=a%26b");
        assert_eq!(url_with_params("https://x/api?p=1", &[("q", "2")]), "https://x/api?p=1&q=2");
    }

    #[test]
    fn bad_shape_is_reported_not_disguised_as_empty_result() {
        assert!(parse_songs(&serde_json::json!({"unexpected": 1})).is_err());
        assert!(parse_songs(&serde_json::json!({"songs": [{"id": 123}]})).is_err());
        assert!(parse_quality_options(&serde_json::json!({})).is_err());
    }

    #[test]
    fn unconfigured_endpoint_returns_classifiable_error() {
        let client = MusicLibClient::new("qq", "");
        let err = client.search("晴天").err().unwrap_or_default();
        assert!(err.contains("unavailable"));
        assert_eq!(crate::contract::classify(&err), ("generic", 3));
    }
}
