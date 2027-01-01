//! QQ 音乐音源：按 Go `github.com/guohuiyuan/music-lib/qq`（commit `cd52402`）逐函数移植。
//!
//! 本文件的职责是「与 Go 原文口径一致」，不是「能跑就行」。因此每条协议细节都标注了
//! Go 侧的出处函数；错误文案、请求形状、字段取值规则（含 `size`/`bitrate` 推导、
//! 歌手拼接符、`extra` 键集合）逐条对齐，便于用同一份 oracle 做联网对照。
//!
//! ## 移植清单（Go → Rust）
//!
//! - `musicu.fcg` **签名搜索**：`qq/search_musicu.go::requestMusicuSearch` / `qqSearchSign`
//!   （SHA1 → hex → 20 字节掩码异或 → `base64.RawStdEncoding` 去 `+`/`/` → `zzc` 拼装）。
//! - 搜索口径：`page_num=1`、`num_per_page=20`、`remoteplace=txt.newclient.top`、
//!   `comm{ct:"19",cv:"1859",uin:"0"}`、UA `Chrome/124`、`Referer: https://y.qq.com/`。
//! - VIP 过滤：`parseQQMusicuSongs(data, isVip)` —— 匿名（或非会员）跳过 `pay.pay_play==1` 的曲目。
//! - 账号探测：`qq/account.go::IsVipAccount` / `probeAccount`（探测曲 `003hKob536i6FA`，
//!   有 cookie 时追加付费探测曲 `0039MnYb0qxYhV` 并读 `vip`/`login` 服务判定会员）。
//! - 取链：`qq/quality.go::fetchQuality` —— `music.vkey.GetVkey` / `UrlGetVkey`，
//!   一次请求 7 档 `filename`（`AI00/Q001/Q000/F000/O801/M800/M500`），`guid` 随机，
//!   命中档位返回 `https://ws.stream.qqmusic.qq.com/<purl>`。
//! - 品质表：`availableQualityOptionsFromPurls` —— 按实际拿到 purl 的档位回推，不拿档位表冒充。
//! - 单曲解析：`qq/qq.go::fetchSongDetail` / `fetchSongDetailByID`（`fcg_play_single_song.fcg`，
//!   iPhone UA + `Referer: http://m.y.qq.com` + 随机国内 IP 头）。
//! - 歌单：`qq/qq.go::fetchPlaylistDetail`（双端点回落、JSONP 剥壳、`subcode` 判定）、
//!   `qq/playlist.go::SearchPlaylist`（soso 接口、`http://` 封面升 https）、
//!   `qq/playlist.go::ParsePlaylist`（query/path/兜底正则三种取 id）。
//! - 专辑：`qq/search_musicu.go::searchMusicuAlbums` + `qq/qq.go::fetchAlbumDetail`
//!   （`music.musichallAlbum.*`，`order=2`、每页 100 首分页）与 `qq/album.go::ParseAlbum`。
//!
//! ## 未移植（下一轮唯一变量）
//!
//! 歌词仍走旧的明文接口 `fcg_query_lyric_new.fcg`；Go 侧走
//! `music.musichallSong.PlayLyricInfo` + QRC 解密（3DES + zlib inflate）+ 逐字 LRC 转换，
//! 需要手写 DES/zlib，单独立一轮做，避免与协议重写混在一个变量里。
//!
//! ## 传输层
//!
//! [`QqTransport`] 抽象出 HTTP：单测注入 [`FakeTransport`]（离线回放，不联网），
//! 运行期用 [`UreqQqTransport`]。cookie 只进请求头，不进错误文案与日志。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::model::{
    normalize_audio_quality, AudioQuality, AudioQualityOption, Extra, Playlist, Song,
};
use crate::registry::{has_capability, Cap};

use super::{
    AlbumProvider, CategoryClient, Client, HotSongProvider, MusicLibClient, ProviderResult,
    RecommendedPlaylistProvider, TopListProvider, UserPlaylistClient,
};

/// 签名搜索网关（Go `qqMusicuSearchEndpoint`）。
pub const MUSICU_SEARCH_URL: &str = "https://u.y.qq.com/cgi-bin/musics.fcg";
/// 非签名网关：取链 `music.vkey.GetVkey`、专辑详情 `music.musichallAlbum.*` 走这里。
pub const MUSICU_URL: &str = "https://u.y.qq.com/cgi-bin/musicu.fcg";
/// 单曲详情（`fetchSongDetail` / `fetchSongDetailByID`）。
pub const SONG_DETAIL_URL: &str = "https://c.y.qq.com/v8/fcg-bin/fcg_play_single_song.fcg";
/// 歌单详情：Go 依次试 i.y.qq.com 与 c.y.qq.com（Go 第二个是 `http://`，
/// Android 9+ 默认禁明文，因此两侧都用 https；端点与路径保持 Go 原文）。
pub const PLAYLIST_DETAIL_URLS: [&str; 2] = [
    "https://i.y.qq.com/qzone-music/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg",
    "https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg",
];
/// 歌单搜索（`SearchPlaylist`）。Go 原文是 `http://`，同样按 https 口径接入。
pub const PLAYLIST_SEARCH_URL: &str =
    "https://c.y.qq.com/soso/fcgi-bin/client_music_search_songlist";
/// 歌词（**旧口径**，见文件头「未移植」）。
pub const LYRIC_URL: &str = "https://i.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg";

/// Go `qq.UserAgent`（iPhone）——详情、取链、歌词用。
const UA_IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 9_1 like Mac OS X) AppleWebKit/601.1.46 (KHTML, like Gecko) Version/9.0 Mobile/13B143 Safari/601.1";
/// Go 歌单详情 / 专辑用的短串 UA。
const UA_WINDOWS_SHORT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
/// Go `qqMusicuSearchUA`。
const UA_SEARCH: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
/// Go `SearchPlaylist` 用的 Chrome/119 UA。
const UA_PLAYLIST_SEARCH: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/119.0.0.0 Safari/537.36";

/// Go `qqMusicuSearchRetries`。
const SEARCH_RETRIES: usize = 2;
/// Go `qqMusicuSearchDelay`。
const SEARCH_DELAY: Duration = Duration::from_millis(250);
/// Go `num_per_page: 20`。
const SEARCH_PAGE_SIZE: i64 = 20;
/// Go `fetchAlbumDetail` 的 `batchSize`。
const ALBUM_PAGE_SIZE: i64 = 100;
/// 分页保险：Go 依靠 `begin+len >= totalNum` 收敛，这里额外封顶避免服务端异常导致死循环。
const ALBUM_MAX_PAGES: usize = 50;

/// Go `qqQualityProbeSongMID`（《起风了》，匿名可拿到 purl）。
const PROBE_SONG_MID: &str = "003hKob536i6FA";
/// Go `qqPaidProbeSongMID`（《晴天》，付费曲；有 cookie 时用于判定会员）。
const PAID_PROBE_SONG_MID: &str = "0039MnYb0qxYhV";

/// 请求面：对齐 Go 每个调用点显式设置的 UA / Referer 组合。
#[derive(Debug, Clone, Copy)]
pub struct HttpFace {
    pub user_agent: &'static str,
    pub referer: &'static str,
}

pub const FACE_SONG_DETAIL: HttpFace = HttpFace {
    user_agent: UA_IPHONE,
    referer: "http://m.y.qq.com",
};
pub const FACE_DOWNLOAD: HttpFace = HttpFace {
    user_agent: UA_IPHONE,
    referer: "http://y.qq.com",
};
pub const FACE_ALBUM: HttpFace = HttpFace {
    user_agent: UA_WINDOWS_SHORT,
    referer: "https://y.qq.com/",
};
pub const FACE_SEARCH: HttpFace = HttpFace {
    user_agent: UA_SEARCH,
    referer: "https://y.qq.com/",
};
pub const FACE_PLAYLIST_DETAIL: HttpFace = HttpFace {
    user_agent: UA_WINDOWS_SHORT,
    referer: "https://y.qq.com/",
};
pub const FACE_PLAYLIST_SEARCH: HttpFace = HttpFace {
    user_agent: UA_PLAYLIST_SEARCH,
    referer: "https://y.qq.com/portal/search.html",
};
pub const FACE_LYRIC: HttpFace = HttpFace {
    user_agent: UA_IPHONE,
    referer: "https://y.qq.com/portal/player.html",
};

/// 传输端口：`get_text` 返回原始文本（JSONP 需要先剥壳再解析）。
pub trait QqTransport: Send + Sync {
    fn get_text(&self, url: &str, face: HttpFace) -> ProviderResult<String>;
    fn post_text(&self, url: &str, body: &[u8], face: HttpFace) -> ProviderResult<String>;
}

/// 运行期传输：ureq + Go 同款头（含随机国内 IP 头，`utils.WithRandomIPHeader`）。
pub struct UreqQqTransport {
    cookie: String,
}

impl UreqQqTransport {
    pub fn new(cookie: &str) -> Self {
        Self {
            cookie: cookie.trim().to_owned(),
        }
    }

    fn finish(result: Result<ureq::Response, ureq::Error>, verb: &str) -> ProviderResult<String> {
        match result {
            Ok(response) => response
                .into_string()
                .map_err(|err| format!("qq http read failed: {err}")),
            // Go `utils.Get` / `utils.Post`：非 200 一律报 "http request failed: status %d"。
            Err(ureq::Error::Status(code, _)) => Err(format!("http {verb} failed: status {code}")),
            Err(err) => Err(format!("qq http {verb} failed: {err}")),
        }
    }

    fn apply_headers(&self, request: ureq::Request, face: HttpFace) -> ureq::Request {
        let ip = random_china_ip();
        let request = request
            .set("User-Agent", face.user_agent)
            .set("Referer", face.referer)
            .set("X-Forwarded-For", &ip)
            .set("X-Real-IP", &ip);
        if self.cookie.is_empty() {
            request
        } else {
            request.set("Cookie", &self.cookie)
        }
    }
}

impl QqTransport for UreqQqTransport {
    fn get_text(&self, url: &str, face: HttpFace) -> ProviderResult<String> {
        let request = self.apply_headers(super::http_agent().get(url), face);
        Self::finish(request.call(), "request")
    }

    fn post_text(&self, url: &str, body: &[u8], face: HttpFace) -> ProviderResult<String> {
        let request = self
            .apply_headers(super::http_agent().post(url), face)
            .set("Content-Type", "application/json");
        Self::finish(request.send_bytes(body), "post")
    }
}

/// QQ 客户端：`Client` 的 9 个端口 + `AlbumProvider` 能力位全部落地。
pub struct QqClient {
    cookie: String,
    transport: Arc<dyn QqTransport>,
    /// 搜索重试次数（Go `qqMusicuSearchRetries`）。
    search_retries: usize,
    /// 重试间隔（Go `qqMusicuSearchDelay`；单测置 0 避免睡眠）。
    retry_delay: Duration,
    /// 其余能力位（toplist/hot/recommend/category/user_playlists）沿用基线客户端口径。
    caps: MusicLibClient,
}

impl QqClient {
    pub fn new(cookie: &str) -> Self {
        let cookie = cookie.trim().to_owned();
        Self {
            transport: Arc::new(UreqQqTransport::new(&cookie)),
            cookie: cookie.clone(),
            search_retries: SEARCH_RETRIES,
            retry_delay: SEARCH_DELAY,
            caps: MusicLibClient::new("qq", &cookie),
        }
    }

    pub fn with_transport(transport: Box<dyn QqTransport>, cookie: &str) -> Self {
        let cookie = cookie.trim().to_owned();
        Self {
            transport: Arc::from(transport),
            cookie: cookie.clone(),
            search_retries: SEARCH_RETRIES,
            retry_delay: SEARCH_DELAY,
            caps: MusicLibClient::new("qq", &cookie),
        }
    }

    pub fn with_retry(mut self, attempts: usize, retry_delay: Duration) -> Self {
        self.search_retries = attempts.max(1);
        self.retry_delay = retry_delay;
        self
    }

    fn has_cookie(&self) -> bool {
        !self.cookie.is_empty()
    }

    fn get(&self, url: &str, face: HttpFace) -> ProviderResult<String> {
        self.transport.get_text(url, face)
    }

    fn post(&self, url: &str, body: &[u8], face: HttpFace) -> ProviderResult<String> {
        self.transport.post_text(url, body, face)
    }

    fn get_json(&self, url: &str, face: HttpFace, what: &str) -> ProviderResult<Value> {
        let body = self.get(url, face)?;
        serde_json::from_str(&body).map_err(|err| format!("qq {what} json parse error: {err}"))
    }

    fn post_json(
        &self,
        url: &str,
        body: Value,
        face: HttpFace,
        what: &str,
    ) -> ProviderResult<Value> {
        let raw = body.to_string();
        let text = self.post(url, raw.as_bytes(), face)?;
        serde_json::from_str(&text).map_err(|err| format!("qq {what} json parse error: {err}"))
    }

    // ---- 签名搜索（Go `requestMusicuSearch`） ----

    /// 返回 `module.data`（Go 里那一层 `json.RawMessage`）。
    fn request_musicu_search(&self, keyword: &str, search_type: i64) -> ProviderResult<Value> {
        let payload = search_body(keyword, search_type);
        let raw = payload.to_string();
        let url = format!("{MUSICU_SEARCH_URL}?sign={}", search_sign(raw.as_bytes()));
        let text = self.post(&url, raw.as_bytes(), FACE_SEARCH)?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|err| format!("qq musicu search response parse error: {err}"))?;

        let code = int_of(&value, "code");
        if code != 0 {
            return Err(format!("qq musicu search error code: {code}"));
        }
        let module = ["req_1", "req", SEARCH_SERVICE]
            .iter()
            .find_map(|key| raw_message(&value, key))
            .ok_or_else(|| "qq musicu search response missing request data".to_owned())?;
        let module_code = int_of(&module, "code");
        if module_code != 0 {
            return Err(format!("qq musicu search API error code: {module_code}"));
        }
        module
            .get("data")
            .cloned()
            .ok_or_else(|| "qq musicu search response missing data".to_owned())
    }

    // ---- 账号探测（Go `qq/account.go`） ----

    /// Go `IsVipAccount`：无 cookie 直接 false（不联网）；有 cookie 走缓存探测。
    fn is_vip_account(&self) -> bool {
        if !self.has_cookie() {
            return false;
        }
        self.probe_account().vip
    }

    /// Go `probeAccount`：探测曲（+ 付费探测曲）一次取链，同时读会员服务。
    fn probe_account(&self) -> AccountProbe {
        let cache = probe_cache();
        if self.has_cookie() {
            if let Ok(guard) = cache.lock() {
                if let Some(hit) = guard.get(&self.cookie) {
                    return hit.clone();
                }
            }
        }

        let mids: Vec<String> = if self.has_cookie() {
            vec![PROBE_SONG_MID.to_owned(), PAID_PROBE_SONG_MID.to_owned()]
        } else {
            vec![PROBE_SONG_MID.to_owned()]
        };
        let candidates: Vec<&QualityCandidate> = QUALITY_CANDIDATES.iter().collect();

        let mut probe = AccountProbe::default();
        match self.fetch_quality(&mids, &candidates, self.has_cookie()) {
            Ok(response) => {
                probe.options = quality_options_from_purls(&mids, &response.purls);
                if self.has_cookie() {
                    let (vip, account_err) = membership(&response.raw);
                    probe.vip = vip;
                    probe.account_err = account_err;
                }
            }
            Err(_) => {
                // Go：`p.qualityErr = errQualityUnavailable`（丢弃底层错误文案）。
                probe.quality_err = Some(QUALITY_UNAVAILABLE.to_owned());
                if self.has_cookie() {
                    probe.account_err = Some(ACCOUNT_UNAVAILABLE.to_owned());
                }
            }
        }

        if self.has_cookie() {
            if let Ok(mut guard) = cache.lock() {
                guard.insert(self.cookie.clone(), probe.clone());
            }
        }
        probe
    }

    // ---- 取链（Go `fetchQuality`） ----

    fn fetch_quality(
        &self,
        mids: &[String],
        candidates: &[&QualityCandidate],
        check_account: bool,
    ) -> ProviderResult<VkeyResponse> {
        let uin = normalize_uin(&self.cookie).parse::<u64>().unwrap_or(0);
        let guid = random_guid();

        let mut filenames: Vec<String> = Vec::new();
        let mut songmids: Vec<String> = Vec::new();
        for mid in mids {
            for candidate in candidates {
                filenames.push(quality_filename(mid, candidate));
                songmids.push(mid.clone());
            }
        }
        let songtypes: Vec<i64> = songmids.iter().map(|_| 0).collect();

        let mut request = json!({
            "comm": {
                "cv": 4747474,
                "ct": 24,
                "format": "json",
                "inCharset": "utf-8",
                "outCharset": "utf-8",
                "notice": 0,
                "platform": "yqq.json",
                "needNewCode": 1,
                "uin": uin,
            },
            "req_1": {
                "module": "music.vkey.GetVkey",
                "method": "UrlGetVkey",
                "param": {
                    "guid": guid,
                    "songmid": songmids,
                    "songtype": songtypes,
                    "uin": uin.to_string(),
                    "loginflag": 1,
                    "platform": "20",
                    "filename": filenames,
                },
            },
        });
        if check_account {
            if let Some(object) = request.as_object_mut() {
                object.insert(
                    "vip".to_owned(),
                    json!({
                        "module": "VipLogin.VipLoginInter",
                        "method": "vip_login_base",
                        "param": {},
                    }),
                );
                object.insert(
                    "login".to_owned(),
                    json!({
                        "module": "music.UserInfo.userInfoServer",
                        "method": "GetLoginUserInfo",
                        "param": {},
                    }),
                );
            }
        }

        let value = self.post_json(MUSICU_URL, request, FACE_DOWNLOAD, "geturl")?;
        match value.get("code").and_then(Value::as_i64) {
            Some(0) => {}
            _ => return Err("qq geturl request failed".to_owned()),
        }

        let batch = value
            .get("req_1")
            .ok_or_else(|| "qq geturl missing response".to_owned())?;
        let batch_code = batch
            .get("code")
            .and_then(Value::as_i64)
            .ok_or_else(|| "qq geturl missing response".to_owned())?;
        if batch_code != 0 {
            return Err(format!("qq geturl api error code: {batch_code}"));
        }

        let mut purls: HashMap<String, String> = HashMap::new();
        if let Some(list) = batch
            .get("data")
            .and_then(|data| data.get("midurlinfo"))
            .and_then(Value::as_array)
        {
            for info in list {
                let filename = str_of(info, "filename").trim();
                let purl = str_of(info, "purl").trim();
                if int_of(info, "result") == 0 && !filename.is_empty() && !purl.is_empty() {
                    purls.insert(filename.to_owned(), purl.to_owned());
                }
            }
        }

        Ok(VkeyResponse { raw: value, purls })
    }

    // ---- 单曲详情（Go `fetchSongDetail` / `fetchSongDetailByID`） ----

    fn song_detail_param(&self, key: &str, value: &str) -> ProviderResult<Song> {
        // Go 固定带 `format=json`：不带时该端点返回 HTML 首页（200 但非 JSON）。
        let url = format!(
            "{SONG_DETAIL_URL}?{}",
            query_string(&[(key, value), ("format", "json")])
        );
        let value = self.get_json(&url, FACE_SONG_DETAIL, "detail")?;
        let item = value
            .get("data")
            .and_then(Value::as_array)
            .and_then(|list| list.first())
            .ok_or_else(|| "song detail not found".to_owned())?;
        Ok(detail_song(item))
    }

    // ---- 专辑（Go `fetchAlbumDetail`） ----

    fn fetch_album_detail(&self, album_mid: &str) -> ProviderResult<(Playlist, Vec<Song>)> {
        let album_mid = album_mid.trim();
        if album_mid.is_empty() {
            return Err("album id is empty".to_owned());
        }

        let detail_request = json!({
            "comm": { "ct": 24, "cv": 0 },
            "album": {
                "module": "music.musichallAlbum.AlbumInfoServer",
                "method": "GetAlbumDetail",
                "param": { "albumMid": album_mid },
            },
        });
        let detail = self.post_json(MUSICU_URL, detail_request, FACE_ALBUM, "album detail")?;
        let album = detail
            .get("album")
            .ok_or_else(|| "qq album detail api error code: 0".to_owned())?;
        let album_code = int_of(album, "code");
        if album_code != 0 {
            return Err(format!("qq album detail api error code: {album_code}"));
        }
        let data = album.get("data").cloned().unwrap_or(Value::Null);
        let basic = data.get("basicInfo").cloned().unwrap_or(Value::Null);
        let resolved_mid = {
            let candidate = str_of(&basic, "albumMid").trim();
            if candidate.is_empty() {
                album_mid.to_owned()
            } else {
                candidate.to_owned()
            }
        };
        let album_name = str_of(&basic, "albumName").trim().to_owned();
        if album_name.is_empty() {
            return Err("album not found".to_owned());
        }
        let publish_date = str_of(&basic, "publishDate").trim().to_owned();
        let description = str_of(&basic, "desc").trim().to_owned();
        let album_id = int_of(&basic, "albumID");
        let company = str_of(data.get("company").unwrap_or(&Value::Null), "name")
            .trim()
            .to_owned();
        let album_artists = join_names(
            data.get("singer")
                .and_then(|singer| singer.get("singerList"))
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .map(|item| str_of(item, "name"))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
            ", ",
        );

        let mut songs: Vec<Song> = Vec::new();
        let mut total = 0_i64;
        for page in 0..ALBUM_MAX_PAGES {
            let begin = (page as i64) * ALBUM_PAGE_SIZE;
            let request = json!({
                "comm": { "ct": 24, "cv": 0 },
                "album": {
                    "module": "music.musichallAlbum.AlbumSongList",
                    "method": "GetAlbumSongList",
                    "param": {
                        "albumMid": resolved_mid,
                        "begin": begin,
                        "num": ALBUM_PAGE_SIZE,
                        "order": 2,
                    },
                },
            });
            let value = self.post_json(MUSICU_URL, request, FACE_ALBUM, "album songs")?;
            let album = value
                .get("album")
                .ok_or_else(|| "qq album songs api error code: 0".to_owned())?;
            let code = int_of(album, "code");
            if code != 0 {
                return Err(format!("qq album songs api error code: {code}"));
            }
            let data = album.get("data").cloned().unwrap_or(Value::Null);
            if total == 0 {
                total = int_of(&data, "totalNum");
            }
            let page_songs = data
                .get("songList")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if page_songs.is_empty() {
                break;
            }
            for entry in &page_songs {
                let info = entry.get("songInfo").cloned().unwrap_or(Value::Null);
                if str_of(&info, "mid").trim().is_empty() {
                    continue;
                }
                songs.push(album_song(&info));
            }
            if (page_songs.len() as i64) < ALBUM_PAGE_SIZE {
                break;
            }
            if total > 0 && begin + page_songs.len() as i64 >= total {
                break;
            }
        }

        let song_count = if total == 0 {
            songs.len() as u64
        } else {
            total.max(0) as u64
        };
        let mut extra = Extra::new();
        extra.insert("type".to_owned(), json!("album"));
        extra.insert("album_id".to_owned(), json!(album_id.to_string()));
        extra.insert("album_mid".to_owned(), json!(resolved_mid));
        extra.insert("company".to_owned(), json!(company));
        extra.insert("publish_time".to_owned(), json!(publish_date));

        let playlist = Playlist {
            id: resolved_mid.clone(),
            name: album_name,
            cover: cover_from_album_mid(&resolved_mid),
            description,
            creator: album_artists,
            song_count,
            extra,
        };
        Ok((playlist, songs))
    }

    // ---- 歌单（Go `fetchPlaylistDetail`） ----

    fn fetch_playlist_detail(&self, id: &str) -> ProviderResult<(Playlist, Vec<Song>)> {
        let params = vec![
            ("type", "1".to_owned()),
            ("json", "1".to_owned()),
            ("utf8", "1".to_owned()),
            ("onlysong", "0".to_owned()),
            ("disstid", id.to_owned()),
            ("format", "json".to_owned()),
            ("g_tk", "5381".to_owned()),
            ("loginUin", "0".to_owned()),
            ("hostUin", "0".to_owned()),
            ("inCharset", "utf8".to_owned()),
            ("outCharset", "utf-8".to_owned()),
            ("notice", "0".to_owned()),
            ("platform", "yqq".to_owned()),
            ("needNewCode", "0".to_owned()),
        ];
        let query = query_string(
            &params
                .iter()
                .map(|(k, v)| (*k, v.as_str()))
                .collect::<Vec<_>>(),
        );

        let mut last_err: Option<String> = None;
        let mut parsed: Option<Value> = None;
        for endpoint in PLAYLIST_DETAIL_URLS {
            let url = format!("{endpoint}?{query}");
            let text = match self.get(&url, FACE_PLAYLIST_DETAIL) {
                Ok(text) => text,
                Err(err) => {
                    last_err = Some(err);
                    continue;
                }
            };
            let body = strip_jsonp_strict(&text);
            match serde_json::from_str::<Value>(&body) {
                Ok(value) => {
                    let has_cdlist = value
                        .get("cdlist")
                        .and_then(Value::as_array)
                        .map(|list| !list.is_empty())
                        .unwrap_or(false);
                    if has_cdlist && int_of(&value, "subcode") == 0 {
                        last_err = None;
                        parsed = Some(value);
                        break;
                    }
                    last_err = Some(format!(
                        "qq playlist detail api error: subcode={} msg={}",
                        int_of(&value, "subcode"),
                        str_of(&value, "msg")
                    ));
                }
                Err(err) => {
                    last_err = Some(format!("qq playlist detail json error: {err}"));
                }
            }
        }

        let value = match parsed {
            Some(value) => value,
            None => {
                return Err(
                    last_err.unwrap_or_else(|| "playlist not found (empty cdlist)".to_owned())
                )
            }
        };
        let cd =
            cdlist_first(&value).ok_or_else(|| "playlist not found (empty cdlist)".to_owned())?;
        let playlist = playlist_from_cd(cd, id);
        let songs = cd
            .get("songlist")
            .and_then(Value::as_array)
            .map(|list| list.iter().map(cdlist_song).collect())
            .unwrap_or_default();
        Ok((playlist, songs))
    }

    // ---- 歌单搜索（Go `SearchPlaylist`） ----

    fn search_playlist_impl(&self, keyword: &str) -> ProviderResult<Vec<Playlist>> {
        let params = [
            ("query", keyword),
            ("page_no", "0"),
            ("num_per_page", "20"),
            ("format", "json"),
            ("remoteplace", "txt.yqq.playlist"),
            ("flag_qc", "0"),
        ];
        let url = format!("{PLAYLIST_SEARCH_URL}?{}", query_string(&params));
        let text = self.get(&url, FACE_PLAYLIST_SEARCH)?;
        let body = strip_jsonp(&text);
        let value: Value = serde_json::from_str(&body)
            .map_err(|err| format!("qq playlist json parse error: {err}"))?;
        let list = value
            .get("data")
            .and_then(|data| data.get("list"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let playlists: Vec<Playlist> = list.iter().map(playlist_from_search_item).collect();
        if playlists.is_empty() {
            return Err("no playlists found".to_owned());
        }
        Ok(playlists)
    }
}

impl Client for QqClient {
    fn search(&self, keyword: &str) -> ProviderResult<Vec<Song>> {
        let keyword = keyword.trim();
        if keyword.is_empty() {
            return Err("qq search: empty keyword".to_owned());
        }
        let is_vip = self.is_vip_account();
        let mut last_err: Option<String> = None;
        for attempt in 0..self.search_retries {
            if attempt > 0 && !self.retry_delay.is_zero() {
                thread::sleep(self.retry_delay);
            }
            match self.request_musicu_search(keyword, 0) {
                Ok(data) => match musicu_songs(&data, is_vip) {
                    Ok(songs) if !songs.is_empty() => return Ok(songs),
                    Ok(_) => last_err = Some("no qq songs found".to_owned()),
                    Err(err) => last_err = Some(err),
                },
                Err(err) => last_err = Some(err),
            }
        }
        match last_err {
            // Go：耗尽重试后，「没有结果」按成功空表返回；真错误才向上抛。
            Some(err) if !err.contains("no qq songs found") => Err(err),
            _ => Ok(Vec::new()),
        }
    }

    fn search_playlist(&self, keyword: &str) -> ProviderResult<Vec<Playlist>> {
        let keyword = keyword.trim();
        if keyword.is_empty() {
            return Err("qq playlist-search: empty keyword".to_owned());
        }
        self.search_playlist_impl(keyword)
    }

    fn get_playlist_songs(&self, id: &str) -> ProviderResult<Vec<Song>> {
        let id = id.trim();
        if id.is_empty() {
            return Err("qq playlist: empty playlist id".to_owned());
        }
        let (_, songs) = self.fetch_playlist_detail(id)?;
        Ok(songs)
    }

    fn get_download_url(&self, song: &Song) -> ProviderResult<String> {
        self.get_download_url_with_quality(song, "auto")
    }

    fn get_lyrics(&self, song: &Song) -> ProviderResult<String> {
        // TODO(S2-p2 变量)：Go 走 musicu `PlayLyricInfo` + QRC 解密；本文件暂留旧明文口径。
        let mid = song.id.trim();
        if mid.is_empty() {
            return Err("qq lyrics: empty song id".to_owned());
        }
        let url = format!(
            "{LYRIC_URL}?{}",
            query_string(&[
                ("songmid", mid),
                ("g_tk", "5381"),
                ("format", "json"),
                ("inCharset", "utf8"),
                ("outCharset", "utf-8"),
                ("nobase64", "1"),
            ])
        );
        let value = self.get_json(&url, FACE_LYRIC, "lyric")?;
        let retcode = int_of(&value, "retcode");
        if retcode != 0 {
            return Err(format!("qq lyrics failed: retcode {retcode}"));
        }
        Ok(str_of(&value, "lyric").to_owned())
    }

    fn parse(&self, link: &str) -> ProviderResult<Song> {
        let link = link.trim();
        if let Some(mid) = extract_song_mid(link) {
            return self.finish_parse(mid);
        }
        let query = url_query(link);
        if let Some(song_id) = query
            .get("songid")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            let mut song = self.song_detail_param("songid", song_id)?;
            if let Ok(url) = self.get_download_url(&song) {
                song.url = url;
            }
            return Ok(song);
        }
        match query
            .get("songmid")
            .and_then(Value::as_str)
            .filter(|mid| !mid.is_empty())
        {
            Some(mid) => self.finish_parse(mid.to_owned()),
            None => Err("invalid qq music link".to_owned()),
        }
    }

    fn parse_playlist(&self, link: &str) -> ProviderResult<(Playlist, Vec<Song>)> {
        let id = extract_playlist_id(link).ok_or_else(|| "invalid qq playlist link".to_owned())?;
        self.fetch_playlist_detail(&id)
    }

    fn available_quality_options(&self) -> ProviderResult<Vec<AudioQualityOption>> {
        let probe = self.probe_account();
        if let Some(err) = probe.quality_err {
            return Err(err);
        }
        Ok(probe.options)
    }

    fn get_download_url_with_quality(&self, song: &Song, quality: &str) -> ProviderResult<String> {
        if song.source != "qq" {
            return Err("source mismatch".to_owned());
        }
        let mid = song
            .extra
            .get("songmid")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| song.id.trim())
            .to_owned();
        if mid.is_empty() {
            return Err("qq song id is empty".to_owned());
        }
        let normalized = normalize_audio_quality(quality)
            .ok_or_else(|| format!("unsupported qq audio quality: {quality}"))?;
        let candidates: Vec<&QualityCandidate> = if normalized == AudioQuality::Auto {
            QUALITY_CANDIDATES.iter().collect()
        } else {
            match QUALITY_CANDIDATES
                .iter()
                .find(|candidate| candidate.value == normalized)
            {
                Some(candidate) => vec![candidate],
                None => {
                    return Err(format!("unsupported qq audio quality: {quality}"));
                }
            }
        };

        let response = self.fetch_quality(std::slice::from_ref(&mid), &candidates, false)?;
        for candidate in &candidates {
            let filename = quality_filename(&mid, candidate);
            if let Some(purl) = response.purls.get(&filename) {
                return Ok(format!("https://ws.stream.qqmusic.qq.com/{purl}"));
            }
        }
        if normalized == AudioQuality::Auto {
            Err("no valid download url found or vip required".to_owned())
        } else {
            Err(format!(
                "qq audio quality {} is unavailable for this song or account",
                normalized
            ))
        }
    }

    fn album(&self) -> Option<&dyn AlbumProvider> {
        if has_capability("qq", Cap::Album) {
            Some(self)
        } else {
            None
        }
    }
    fn toplist(&self) -> Option<&dyn TopListProvider> {
        if has_capability("qq", Cap::Toplist) {
            Some(&self.caps)
        } else {
            None
        }
    }
    fn hot_songs(&self) -> Option<&dyn HotSongProvider> {
        if has_capability("qq", Cap::HotSongs) {
            Some(&self.caps)
        } else {
            None
        }
    }
    fn recommend(&self) -> Option<&dyn RecommendedPlaylistProvider> {
        if has_capability("qq", Cap::Recommend) {
            Some(&self.caps)
        } else {
            None
        }
    }
    fn category(&self) -> Option<&dyn CategoryClient> {
        if has_capability("qq", Cap::Category) {
            Some(&self.caps)
        } else {
            None
        }
    }
    fn user_playlists(&self) -> Option<&dyn UserPlaylistClient> {
        if has_capability("qq", Cap::UserPlaylists) {
            Some(&self.caps)
        } else {
            None
        }
    }
}

impl QqClient {
    fn finish_parse(&self, mid: String) -> ProviderResult<Song> {
        let mut song = self.song_detail_param("songmid", &mid)?;
        if let Ok(url) = self.get_download_url(&song) {
            song.url = url;
        }
        Ok(song)
    }
}

impl AlbumProvider for QqClient {
    fn search_album(&self, keyword: &str) -> ProviderResult<Vec<Playlist>> {
        let keyword = keyword.trim();
        if keyword.is_empty() {
            return Err("qq album-search: empty keyword".to_owned());
        }
        let mut last_err: Option<String> = None;
        for attempt in 0..self.search_retries {
            if attempt > 0 && !self.retry_delay.is_zero() {
                thread::sleep(self.retry_delay);
            }
            match self.request_musicu_search(keyword, 2) {
                Ok(data) => match musicu_albums(&data) {
                    Ok(albums) if !albums.is_empty() => return Ok(albums),
                    Ok(_) => last_err = Some("no albums found".to_owned()),
                    Err(err) => last_err = Some(err),
                },
                Err(err) => last_err = Some(err),
            }
        }
        Err(last_err.unwrap_or_else(|| "no albums found".to_owned()))
    }

    fn get_album_songs(&self, id: &str) -> ProviderResult<Vec<Song>> {
        let (_, songs) = self.fetch_album_detail(id)?;
        Ok(songs)
    }

    fn parse_album(&self, link: &str) -> ProviderResult<(Playlist, Vec<Song>)> {
        let mid = scan_after(link, "albumDetail/", is_word)
            .or_else(|| scan_after(link, "album/", is_word))
            .or_else(|| scan_after(link, "albummid=", is_word));
        match mid {
            Some(mid) => self.fetch_album_detail(&mid),
            None => Err("invalid qq album link".to_owned()),
        }
    }
}

/// 注入 `providers::set_provider_factory` 的工厂。
pub fn factory(source: &str, cookie: &str) -> Box<dyn Client> {
    if crate::registry::normalize_source(source) == "qq" {
        Box::new(QqClient::new(cookie))
    } else {
        Box::new(MusicLibClient::new(source, cookie))
    }
}

// ---- 协议体构造 ----

const SEARCH_SERVICE: &str = "music.search.SearchCgiService";

fn search_body(keyword: &str, search_type: i64) -> Value {
    json!({
        "comm": { "ct": "19", "cv": "1859", "uin": "0" },
        "req_1": {
            "module": SEARCH_SERVICE,
            "method": "DoSearchForQQMusicDesktop",
            "param": {
                "grp": 1,
                "num_per_page": SEARCH_PAGE_SIZE,
                "page_num": 1,
                "query": keyword,
                "remoteplace": "txt.newclient.top",
                "searchid": search_id(),
                "search_type": search_type,
            },
        },
    })
}

/// Go：`ToUpper(ReplaceAll(qqUUID(),"-","")) + %05d(UnixMilli()%100000)`。
fn search_id() -> String {
    let uuid = qq_uuid();
    let digits = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() % 100_000)
        .unwrap_or(0);
    format!("{}{digits:05}", uuid.replace('-', "").to_uppercase())
}

/// Go `qqSearchSign`：SHA1 → hex → 掩码异或 → base64(raw,std) 去 `+`/`/` → `zzc` 拼装。
pub fn search_sign(body: &[u8]) -> String {
    const MASK: [u8; 20] = [
        89, 39, 179, 150, 218, 82, 58, 252, 177, 52, 186, 123, 120, 64, 242, 133, 143, 161, 121,
        179,
    ];
    let mut digest = sha1(body);
    let hash = hex_lower(&digest);
    for (index, byte) in MASK.iter().enumerate() {
        digest[index] ^= byte;
    }
    let mut middle = base64_raw_std(&digest);
    middle.retain(|ch| ch != '+' && ch != '/');
    let pick = |indices: &[usize]| -> String {
        indices
            .iter()
            .filter_map(|index| hash.as_bytes().get(*index).map(|byte| *byte as char))
            .collect()
    };
    format!(
        "zzc{}{}{}",
        pick(&[23, 14, 6, 36, 16, 7, 19]),
        middle.to_lowercase(),
        pick(&[16, 1, 32, 12, 19, 27, 8, 5]),
    )
}

/// Go `qualityFilename`：`prefix + mid + mid + "." + ext`（mid 拼两次）。
fn quality_filename(mid: &str, candidate: &QualityCandidate) -> String {
    format!("{}{mid}{mid}.{}", candidate.prefix, candidate.ext)
}

// ---- 档位表（Go `qqQualityCandidates` 顺序即 auto 优先级） ----

struct QualityCandidate {
    value: AudioQuality,
    prefix: &'static str,
    ext: &'static str,
    label: &'static str,
    format: &'static str,
    bitrate: i32,
}

const QUALITY_CANDIDATES: [QualityCandidate; 7] = [
    QualityCandidate {
        value: AudioQuality::Jymaster,
        prefix: "AI00",
        ext: "flac",
        label: "臻品母带",
        format: "flac",
        bitrate: 0,
    },
    QualityCandidate {
        value: AudioQuality::Atmos51,
        prefix: "Q001",
        ext: "flac",
        label: "全景声 5.1",
        format: "flac",
        bitrate: 0,
    },
    QualityCandidate {
        value: AudioQuality::Dolby,
        prefix: "Q000",
        ext: "flac",
        label: "全景声 2.0",
        format: "flac",
        bitrate: 0,
    },
    QualityCandidate {
        value: AudioQuality::Lossless,
        prefix: "F000",
        ext: "flac",
        label: "无损音质",
        format: "flac",
        bitrate: 0,
    },
    QualityCandidate {
        value: AudioQuality::Ultra,
        prefix: "O801",
        ext: "ogg",
        label: "超高品质",
        format: "ogg",
        bitrate: 640,
    },
    QualityCandidate {
        value: AudioQuality::Exhigh,
        prefix: "M800",
        ext: "mp3",
        label: "高品质",
        format: "mp3",
        bitrate: 320,
    },
    QualityCandidate {
        value: AudioQuality::Standard,
        prefix: "M500",
        ext: "mp3",
        label: "标准音质",
        format: "mp3",
        bitrate: 128,
    },
];

fn quality_options_from_purls(
    mids: &[String],
    purls: &HashMap<String, String>,
) -> Vec<AudioQualityOption> {
    QUALITY_CANDIDATES
        .iter()
        .filter(|candidate| {
            mids.iter()
                .any(|mid| purls.contains_key(&quality_filename(mid, candidate)))
        })
        .map(|candidate| AudioQualityOption {
            value: candidate.value,
            label: candidate.label.to_owned(),
            format: candidate.format.to_owned(),
            bitrate: candidate.bitrate,
        })
        .collect()
}

// ---- 账号会员判定（Go `accountResponse.membership`） ----

const LOGIN_UNCONFIRMED: &str = "未能确认 QQ 音乐登录状态，请重新扫码登录";
const ACCOUNT_UNAVAILABLE: &str = "未能查询 QQ 音乐会员状态，重新登录或重启服务后可重试";
const QUALITY_UNAVAILABLE: &str = "QQ 音乐音质查询失败，重新登录或重启服务后可重试";

#[derive(Clone, Default)]
struct AccountProbe {
    vip: bool,
    options: Vec<AudioQualityOption>,
    quality_err: Option<String>,
    account_err: Option<String>,
}

struct VkeyResponse {
    raw: Value,
    purls: HashMap<String, String>,
}

fn probe_cache() -> &'static Mutex<HashMap<String, AccountProbe>> {
    static CACHE: OnceLock<Mutex<HashMap<String, AccountProbe>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Go `accountResponse.membership()`：返回 `(是否会员, 账号态错误文案)`。
fn membership(raw: &Value) -> (bool, Option<String>) {
    let login = raw.get("login");
    let vip = raw.get("vip");

    let login_code = login
        .and_then(|service| service.get("code"))
        .and_then(Value::as_i64);
    let vip_code = vip
        .and_then(|service| service.get("code"))
        .and_then(Value::as_i64);

    let login_ok = login_code.is_some();
    let vip_ok = vip_code == Some(0);

    let identity = vip
        .and_then(|service| service.get("data"))
        .map(|data| {
            let identity_vip = data
                .get("identity")
                .and_then(|identity| identity.get("vip").or_else(|| identity.get("VIP")))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let identity_svip = data
                .get("identity")
                .and_then(|identity| identity.get("svip").or_else(|| identity.get("SVIP")))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let data_svip = data.get("svip").and_then(Value::as_i64).unwrap_or(0);
            (identity_vip, identity_svip, data_svip)
        })
        .unwrap_or((0, 0, 0));
    let member = vip_ok && (identity.0 > 0 || identity.1 > 0 || identity.2 > 0);

    if login_code == Some(1000) || vip_code == Some(1000) {
        return (member, Some(LOGIN_UNCONFIRMED.to_owned()));
    }
    if member {
        return (true, None);
    }
    if !vip_ok || !login_ok || login_code != Some(0) || identity.0 == 0 {
        return (false, Some(ACCOUNT_UNAVAILABLE.to_owned()));
    }
    (false, None)
}

// ---- JSON 归一 ----

fn raw_message(value: &Value, key: &str) -> Option<Value> {
    let field = value.get(key)?;
    match field {
        Value::Null => None,
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed == "null" {
                return None;
            }
            serde_json::from_str(trimmed).ok()
        }
        Value::Object(_) => Some(field.clone()),
        _ => None,
    }
}

/// Go `decodeQQMusicuList`：`""` / `"null"` / 以 `"` 开头 → 空列表。
fn musicu_list(value: Option<&Value>) -> ProviderResult<Vec<Value>> {
    let Some(field) = value else {
        return Ok(Vec::new());
    };
    let items = match field {
        Value::Array(items) => items.clone(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed == "null" || trimmed.starts_with('"') {
                return Ok(Vec::new());
            }
            serde_json::from_str::<Vec<Value>>(trimmed)
                .map_err(|err| format!("qq musicu list parse error: {err}"))?
        }
        Value::Null => return Ok(Vec::new()),
        _ => return Ok(Vec::new()),
    };
    Ok(items)
}

fn musicu_songs(data: &Value, is_vip: bool) -> ProviderResult<Vec<Song>> {
    let list = data
        .get("body")
        .and_then(|body| body.get("song"))
        .and_then(|song| song.get("list"));
    let items = musicu_list(list)?;
    Ok(items
        .iter()
        .filter_map(|item| musicu_song(item, is_vip))
        .collect())
}

fn musicu_albums(data: &Value) -> ProviderResult<Vec<Playlist>> {
    let list = data
        .get("body")
        .and_then(|body| body.get("album"))
        .and_then(|album| album.get("list"));
    let items = match musicu_list(list) {
        Ok(items) => items,
        Err(_) => {
            let raw = list.and_then(Value::as_str).unwrap_or("").trim();
            serde_json::from_str::<Vec<Value>>(raw)
                .map_err(|err| format!("qq musicu album list parse error: {err}"))?
        }
    };
    Ok(items
        .iter()
        .filter_map(|item| {
            let mid = str_of(item, "albumMID").trim().to_owned();
            let name = str_of(item, "albumName").trim().to_owned();
            if mid.is_empty() || name.is_empty() {
                return None;
            }
            let mut extra = Extra::new();
            extra.insert("type".to_owned(), json!("album"));
            extra.insert(
                "album_id".to_owned(),
                json!(int_of(item, "albumID").to_string()),
            );
            extra.insert("album_mid".to_owned(), json!(mid));
            extra.insert(
                "publish_time".to_owned(),
                json!(str_of(item, "publicTime").trim()),
            );
            Some(Playlist {
                id: mid.clone(),
                name,
                cover: cover_from_album_mid(&mid),
                description: String::new(),
                creator: str_of(item, "singerName").trim().to_owned(),
                song_count: int_of(item, "song_count").max(0) as u64,
                extra,
            })
        })
        .collect())
}

/// Go `parseQQMusicuSongs` 的单条映射（含 VIP 过滤）。
fn musicu_song(item: &Value, is_vip: bool) -> Option<Song> {
    let mid = str_of(item, "mid").trim().to_owned();
    let pay_play = int_of(item.get("pay").unwrap_or(&Value::Null), "pay_play");
    if mid.is_empty() || (!is_vip && pay_play == 1) {
        return None;
    }
    let name = {
        let trimmed = str_of(item, "name").trim();
        if trimmed.is_empty() {
            str_of(item, "title").trim().to_owned()
        } else {
            trimmed.to_owned()
        }
    };
    if name.is_empty() {
        return None;
    }

    let artists = join_names(
        item.get("singer")
            .and_then(Value::as_array)
            .map(|list| list.iter().map(|singer| str_of(singer, "name")).collect())
            .unwrap_or_default(),
        "、",
    );
    let album = item.get("album").unwrap_or(&Value::Null);
    let file = item.get("file").unwrap_or(&Value::Null);
    let album_mid = str_of(album, "mid").trim().to_owned();
    let interval = int_of(item, "interval");
    let (size, bitrate) =
        size_and_bitrate(file, interval, "size_128mp3", "size_320mp3", "size_flac");

    let mut extra = Extra::new();
    extra.insert("songmid".to_owned(), json!(mid));
    extra.insert("song_id".to_owned(), json!(int_of(item, "id").to_string()));
    if !album_mid.is_empty() {
        extra.insert("album_mid".to_owned(), json!(album_mid));
    }

    Some(Song {
        source: "qq".to_owned(),
        id: mid.clone(),
        name,
        artist: artists,
        album: str_of(album, "name").trim().to_owned(),
        duration: interval,
        size,
        bitrate,
        url: String::new(),
        ext: String::new(),
        cover: cover_from_album_mid(&album_mid),
        link: format!("https://y.qq.com/n/ryqq/songDetail/{mid}"),
        extra,
        is_vip: pay_play == 1,
    })
}

/// 歌单 `songlist` 条目（Go `fetchPlaylistDetail` 的映射）。
fn cdlist_song(item: &Value) -> Song {
    let mid = str_of(item, "songmid").trim().to_owned();
    let artists = join_names(
        item.get("singer")
            .and_then(Value::as_array)
            .map(|list| list.iter().map(|singer| str_of(singer, "name")).collect())
            .unwrap_or_default(),
        "、",
    );
    let album_mid = str_of(item, "albummid").trim().to_owned();
    let interval = int_of(item, "interval");
    let (size, bitrate) = size_and_bitrate(item, interval, "size128", "size320", "sizeflac");

    let mut extra = Extra::new();
    extra.insert("songmid".to_owned(), json!(mid));

    Song {
        source: "qq".to_owned(),
        id: mid.clone(),
        name: str_of(item, "songname").to_owned(),
        artist: artists,
        album: str_of(item, "albumname").to_owned(),
        duration: interval,
        size,
        bitrate,
        url: String::new(),
        ext: String::new(),
        cover: cover_from_album_mid(&album_mid),
        link: format!("https://y.qq.com/n/ryqq/songDetail/{mid}"),
        extra,
        is_vip: false,
    }
}

/// 专辑曲目（Go `fetchAlbumDetail` 的映射，注意歌手拼接用 `", "`）。
fn album_song(info: &Value) -> Song {
    let mid = str_of(info, "mid").trim().to_owned();
    let artists = join_names(
        info.get("singer")
            .and_then(Value::as_array)
            .map(|list| list.iter().map(|singer| str_of(singer, "name")).collect())
            .unwrap_or_default(),
        ", ",
    );
    let album = info.get("album").unwrap_or(&Value::Null);
    let album_mid = str_of(album, "mid").trim().to_owned();
    let interval = int_of(info, "interval");
    let (size, bitrate) = size_and_bitrate(
        info.get("file").unwrap_or(&Value::Null),
        interval,
        "size_128mp3",
        "size_320mp3",
        "size_flac",
    );

    let mut extra = Extra::new();
    extra.insert("songmid".to_owned(), json!(mid));
    extra.insert("album_mid".to_owned(), json!(album_mid));
    extra.insert(
        "album_id".to_owned(),
        json!(int_of(album, "id").to_string()),
    );

    Song {
        source: "qq".to_owned(),
        id: mid.clone(),
        name: str_of(info, "name").to_owned(),
        artist: artists,
        album: str_of(album, "name").to_owned(),
        duration: interval,
        size,
        bitrate,
        url: String::new(),
        ext: String::new(),
        cover: cover_from_album_mid(&album_mid),
        link: format!("https://y.qq.com/n/ryqq/songDetail/{mid}"),
        extra,
        is_vip: false,
    }
}

/// 单曲详情（Go `fetchSongDetail`）：`extra` 只有 `songmid` + `song_id`。
fn detail_song(item: &Value) -> Song {
    let mid = str_of(item, "mid").trim().to_owned();
    let artists = join_names(
        item.get("singer")
            .and_then(Value::as_array)
            .map(|list| list.iter().map(|singer| str_of(singer, "name")).collect())
            .unwrap_or_default(),
        "、",
    );
    let album = item.get("album").unwrap_or(&Value::Null);
    let album_mid = str_of(album, "mid").trim().to_owned();

    let mut extra = Extra::new();
    extra.insert("songmid".to_owned(), json!(mid));
    extra.insert("song_id".to_owned(), json!(int_of(item, "id").to_string()));

    Song {
        source: "qq".to_owned(),
        id: mid.clone(),
        name: str_of(item, "name").to_owned(),
        artist: artists,
        album: str_of(album, "name").to_owned(),
        duration: int_of(item, "interval"),
        size: 0,
        bitrate: 0,
        url: String::new(),
        ext: String::new(),
        cover: cover_from_album_mid(&album_mid),
        link: format!("https://y.qq.com/n/ryqq/songDetail/{mid}"),
        extra,
        is_vip: false,
    }
}

/// Go 的 size/bitrate 推导：flac > 320 > 128，flac 档的 bitrate 由时长反推。
fn size_and_bitrate(
    file: &Value,
    interval: i64,
    key_128: &str,
    key_320: &str,
    key_flac: &str,
) -> (u64, i32) {
    let size_128 = int_of(file, key_128);
    let size_320 = int_of(file, key_320);
    let size_flac = int_of(file, key_flac);
    let to_u64 = |value: i64| value.max(0) as u64;

    if size_flac > 0 {
        let bitrate = if interval > 0 {
            ((size_flac.saturating_mul(8)) / 1000 / interval) as i32
        } else {
            800
        };
        (to_u64(size_flac), bitrate)
    } else if size_320 > 0 {
        (to_u64(size_320), 320)
    } else {
        (to_u64(size_128), 128)
    }
}

fn playlist_from_cd(cd: &Value, id: &str) -> Playlist {
    Playlist {
        id: id.to_owned(),
        name: str_of(cd, "dissname").to_owned(),
        cover: str_of(cd, "logo").to_owned(),
        description: str_of(cd, "desc").to_owned(),
        creator: str_of(cd, "nickname").to_owned(),
        song_count: int_of(cd, "songnum").max(0) as u64,
        extra: Extra::new(),
    }
}

fn playlist_from_search_item(item: &Value) -> Playlist {
    Playlist {
        id: str_of(item, "dissid").to_owned(),
        name: str_of(item, "dissname").to_owned(),
        cover: https_cover(str_of(item, "imgurl")),
        description: String::new(),
        creator: str_of(item.get("creator").unwrap_or(&Value::Null), "name").to_owned(),
        song_count: int_of(item, "song_count").max(0) as u64,
        extra: Extra::new(),
    }
}

// ---- 小工具 ----

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn int_of(value: &Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(|field| field.as_i64().or_else(|| field.as_u64().map(|n| n as i64)))
        .unwrap_or(0)
}

fn cdlist_first(value: &Value) -> Option<&Value> {
    value
        .get("cdlist")
        .and_then(Value::as_array)
        .and_then(|list| list.first())
}

fn join_names(names: Vec<&str>, separator: &str) -> String {
    names
        .into_iter()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

fn cover_from_album_mid(album_mid: &str) -> String {
    if album_mid.is_empty() {
        String::new()
    } else {
        format!("https://y.gtimg.cn/music/photo_new/T002R300x300M000{album_mid}.jpg")
    }
}

fn https_cover(url: &str) -> String {
    match url.strip_prefix("http://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_owned(),
    }
}

/// Go 的 JSONP 剥壳（两种略有差异的判定，这里按歌单详情/歌单搜索并集实现）。
/// Go 歌单搜索的剥壳：只要出现 `(` 和 `)` 就取中间（不校验结尾）。
fn strip_jsonp(text: &str) -> String {
    let trimmed = text.trim();
    if let (Some(start), Some(end)) = (trimmed.find('('), trimmed.rfind(')')) {
        if start < end {
            return trimmed[start + 1..end].to_owned();
        }
    }
    trimmed.to_owned()
}

/// Go 歌单详情的剥壳：**先要求整串以 `)` 结尾**再剥。
/// 歌单 JSON 本身含括号（封面 URL、歌名），宽松剥离会把正常 JSON 切成碎片。
fn strip_jsonp_strict(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.ends_with(')') {
        return strip_jsonp(trimmed);
    }
    trimmed.to_owned()
}

/// Go `url.Values.Encode`：按 key 排序、`k=v` 以 `&` 连接（值做百分号编码）。
fn query_string(params: &[(&str, &str)]) -> String {
    let mut sorted: Vec<(&str, &str)> = params.to_vec();
    sorted.sort_by(|left, right| left.0.cmp(right.0));
    sorted
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 极简 query 解析（Go `url.Parse(...).Query().Get`），只取第一个同名参数。
fn url_query(link: &str) -> Map<String, Value> {
    let mut map = Map::new();
    let Some((_, query)) = link.split_once('?') else {
        return map;
    };
    let query = query.split('#').next().unwrap_or(query);
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let key = percent_decode(key);
        if map.contains_key(&key) {
            continue;
        }
        map.insert(key, Value::String(percent_decode(value)));
    }
    map
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = &value[index + 1..index + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extract_song_mid(link: &str) -> Option<String> {
    scan_after(link, "songDetail/", is_word)
}

fn extract_playlist_id(link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty() {
        return None;
    }
    let (path, query) = match link.split_once('?') {
        Some((path, query)) => (path, Some(query.split('#').next().unwrap_or(query))),
        None => (link, None),
    };
    if path.to_lowercase().contains("playlist") {
        if let Some(query) = query {
            for pair in query.split('&') {
                if let Some((key, value)) = pair.split_once('=') {
                    if matches!(key, "id" | "disstid" | "dissid") {
                        if let Some(id) = normalize_playlist_id(value) {
                            return Some(id);
                        }
                    }
                }
            }
        }
    }
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    for (index, segment) in segments.iter().enumerate() {
        if segment.eq_ignore_ascii_case("playlist") {
            if let Some(next) = segments.get(index + 1) {
                if let Some(id) = normalize_playlist_id(next) {
                    return Some(id);
                }
            }
        }
    }
    scan_digit_id(link)
}

fn normalize_playlist_id(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || !value.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some(value.to_owned())
}

/// 取 `playlist/<digits>` 且要求数字后是 `/`、`?`、`#` 或串尾（Go 兜底正则的等价实现）。
fn scan_digit_id(haystack: &str) -> Option<String> {
    let mut from = 0;
    while let Some(offset) = haystack[from..].find("playlist/") {
        let start = from + offset + "playlist/".len();
        let rest = &haystack[start..];
        let token: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        let tail_ok = rest[token.len()..]
            .chars()
            .next()
            .map(|ch| matches!(ch, '/' | '?' | '#'))
            .unwrap_or(true);
        if !token.is_empty() && tail_ok {
            return Some(token);
        }
        from = start;
    }
    None
}

fn is_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn scan_after(haystack: &str, marker: &str, accept: fn(char) -> bool) -> Option<String> {
    let mut search_from = 0;
    while let Some(offset) = haystack[search_from..].find(marker) {
        let start = search_from + offset + marker.len();
        let rest = &haystack[start..];
        let token: String = rest.chars().take_while(|ch| accept(*ch)).collect();
        if !token.is_empty() {
            return Some(token);
        }
        search_from = start;
    }
    None
}

/// Go `normalizeQQUIN`：依次取 cookie 里的 uin 字段，去掉前导 `o` 与 `0`。
fn normalize_uin(cookie: &str) -> String {
    const KEYS: [&str; 9] = [
        "wxuin",
        "uin",
        "ptui_loginuin",
        "luin",
        "pt2gguin",
        "superuin",
        "p_uin",
        "musicid",
        "userid",
    ];
    for key in KEYS {
        if let Some(value) = cookie_value(cookie, key) {
            let trimmed = value.trim();
            let trimmed = trimmed.strip_prefix('o').unwrap_or(trimmed);
            let trimmed = trimmed.trim_start_matches('0');
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    String::new()
}

fn cookie_value(cookie: &str, key: &str) -> Option<String> {
    for part in cookie.split(';') {
        let part = part.trim();
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        if name.trim() == key {
            return Some(value.to_owned());
        }
    }
    None
}

// ---- 随机数（不引 rand crate：纳秒时钟 + 递增计数器做伪随机） ----

fn next_rand() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = nanos ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    state ^= state >> 33;
    state = state.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    state ^= state >> 33;
    state
}

/// Go `qqUUID`：16 字节随机（版本/变体位设置）→ 8-4-4-4-12。
fn qq_uuid() -> String {
    let mut bytes = [0_u8; 16];
    for chunk in bytes.chunks_mut(8) {
        let value = next_rand().to_le_bytes();
        chunk.copy_from_slice(&value[..chunk.len()]);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex_lower(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Go `guid`：`rand(0..9e9) + 1e9` 的十进制串。
fn random_guid() -> String {
    format!("{}", 1_000_000_000 + next_rand() % 9_000_000_000)
}

/// Go `RandomChinaIP` + `WithRandomIPHeader`。
fn random_china_ip() -> String {
    const PREFIXES: [(u8, u8); 9] = [
        (116, 255),
        (116, 228),
        (218, 192),
        (124, 0),
        (14, 132),
        (183, 14),
        (58, 14),
        (113, 116),
        (120, 230),
    ];
    let prefix = PREFIXES[(next_rand() % PREFIXES.len() as u64) as usize];
    format!(
        "{}.{}.{}.{}",
        prefix.0,
        prefix.1,
        1 + next_rand() % 254,
        1 + next_rand() % 254
    )
}

// ---- SHA1 / hex / base64（Go 标准库对应物，不引新依赖） ----

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn base64_raw_std(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let byte0 = chunk[0] as u32;
        let byte1 = *chunk.get(1).unwrap_or(&0) as u32;
        let byte2 = *chunk.get(2).unwrap_or(&0) as u32;
        let combined = (byte0 << 16) | (byte1 << 8) | byte2;
        out.push(ALPHABET[((combined >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((combined >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((combined >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(combined & 0x3f) as usize] as char);
        }
    }
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;

    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for block in message.as_chunks::<64>().0 {
        let mut words = [0_u32; 80];
        for index in 0..16 {
            words[index] = u32::from_be_bytes([
                block[index * 4],
                block[index * 4 + 1],
                block[index * 4 + 2],
                block[index * 4 + 3],
            ]);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999_u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut digest = [0_u8; 20];
    for (index, word) in h.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// 按 URL 子串路由的假传输：离线回放，并记录每次请求。
    #[derive(Clone)]
    pub struct FakeTransport {
        inner: Arc<Mutex<FakeState>>,
    }

    struct FakeState {
        routes: Vec<(String, String)>,
        calls: Vec<(String, Option<String>)>,
    }

    impl FakeTransport {
        pub fn new(routes: &[(&str, &str)]) -> Self {
            Self {
                inner: Arc::new(Mutex::new(FakeState {
                    routes: routes
                        .iter()
                        .map(|(pattern, body)| ((*pattern).to_owned(), (*body).to_owned()))
                        .collect(),
                    calls: Vec::new(),
                })),
            }
        }

        fn resolve(&self, url: &str, request_body: Option<&str>) -> ProviderResult<String> {
            let haystack = format!("{url}\n{}", request_body.unwrap_or(""));
            let guard = self.inner.lock().unwrap();
            for (pattern, body) in &guard.routes {
                if haystack.contains(pattern.as_str()) {
                    return Ok(body.clone());
                }
            }
            Err(format!("fake transport: no route for {url}"))
        }

        fn record(&self, url: &str, body: Option<String>) {
            let mut guard = self.inner.lock().unwrap();
            guard.calls.push((url.to_owned(), body));
        }

        pub fn calls(&self) -> Vec<(String, Option<String>)> {
            self.inner.lock().unwrap().calls.clone()
        }
    }

    impl QqTransport for FakeTransport {
        fn get_text(&self, url: &str, _face: HttpFace) -> ProviderResult<String> {
            self.record(url, None);
            self.resolve(url, None)
        }

        fn post_text(&self, url: &str, body: &[u8], _face: HttpFace) -> ProviderResult<String> {
            let body = String::from_utf8_lossy(body).into_owned();
            self.record(url, Some(body.clone()));
            self.resolve(url, Some(&body))
        }
    }

    fn client(routes: &[(&str, &str)]) -> QqClient {
        client_with_cookie(routes, "")
    }

    fn client_with_cookie(routes: &[(&str, &str)], cookie: &str) -> QqClient {
        QqClient::with_transport(Box::new(FakeTransport::new(routes)), cookie)
            .with_retry(1, Duration::ZERO)
    }

    const SEARCH_RESPONSE: &str = r#"{
        "code": 0,
        "req_1": {
            "code": 0,
            "data": {
                "body": {
                    "song": {
                        "list": [
                            {
                                "id": 97773,
                                "mid": "0039MnYb0qxYhV",
                                "name": "晴天",
                                "title": "晴天",
                                "interval": 269,
                                "singer": [{"name": "周杰伦"}],
                                "album": {"id": 8220, "mid": "000MkMni19ClKG", "name": "叶惠美"},
                                "file": {"size_128mp3": 4308949, "size_320mp3": 10772363, "size_flac": 30000000},
                                "pay": {"pay_play": 1}
                            },
                            {
                                "id": 97774,
                                "mid": "003OUlho2HcRHC",
                                "name": "晴天 (Live)",
                                "interval": 0,
                                "singer": [{"name": "周杰伦"}, {"name": " "}],
                                "album": {"id": 0, "mid": "", "name": ""},
                                "file": {"size_128mp3": 1000, "size_320mp3": 0, "size_flac": 0},
                                "pay": {"pay_play": 0}
                            }
                        ]
                    }
                }
            }
        }
    }"#;

    #[test]
    fn sha1_matches_known_vectors() {
        assert_eq!(
            hex_lower(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex_lower(&sha1(b"")),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        assert_eq!(
            hex_lower(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn base64_raw_std_matches_go() {
        assert_eq!(base64_raw_std(b""), "");
        assert_eq!(base64_raw_std(b"f"), "Zg");
        assert_eq!(base64_raw_std(b"fo"), "Zm8");
        assert_eq!(base64_raw_std(b"foo"), "Zm9v");
        assert_eq!(base64_raw_std(b"foob"), "Zm9vYg");
        assert_eq!(base64_raw_std(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn search_sign_has_zzc_shape() {
        let sign = search_sign(br#"{"a":1}"#);
        assert!(sign.starts_with("zzc"), "{sign}");
        // middle 是 27 字符 base64，去掉 '+' '/' 后可能少 1~2 个字符。
        assert!((43..=45).contains(&sign.len()), "{sign}");
        assert!(
            sign[3..].chars().all(|ch| ch.is_ascii_alphanumeric()),
            "{sign}"
        );
        assert!(!sign.contains('+') && !sign.contains('/'));
        assert_eq!(sign, search_sign(br#"{"a":1}"#));
        assert_ne!(sign, search_sign(br#"{"a":2}"#));
    }

    #[test]
    fn search_request_is_signed_and_go_shaped() {
        let transport = FakeTransport::new(&[("musics.fcg", SEARCH_RESPONSE)]);
        let client =
            QqClient::with_transport(Box::new(transport.clone()), "").with_retry(1, Duration::ZERO);
        let songs = client.search("晴天").unwrap();
        assert_eq!(songs.len(), 1, "匿名下 VIP 曲应被过滤");

        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        let url = &calls[0].0;
        assert!(url.starts_with(MUSICU_SEARCH_URL), "{url}");
        assert!(url.contains("?sign=zzc"), "{url}");

        let body: Value = serde_json::from_str(calls[0].1.as_deref().unwrap()).unwrap();
        assert_eq!(body["comm"]["ct"], "19");
        assert_eq!(body["comm"]["cv"], "1859");
        assert_eq!(body["comm"]["uin"], "0");
        let param = &body["req_1"]["param"];
        assert_eq!(body["req_1"]["module"], SEARCH_SERVICE);
        assert_eq!(body["req_1"]["method"], "DoSearchForQQMusicDesktop");
        assert_eq!(param["page_num"], 1);
        assert_eq!(param["num_per_page"], 20);
        assert_eq!(param["remoteplace"], "txt.newclient.top");
        assert_eq!(param["search_type"], 0);
        let search_id = param["searchid"].as_str().unwrap();
        assert_eq!(search_id.len(), 37, "{search_id}");
        assert!(search_id[..32].chars().all(|ch| ch.is_ascii_hexdigit()));
    }

    #[test]
    fn search_maps_go_fields() {
        let songs = client(&[("musics.fcg", SEARCH_RESPONSE)])
            .search("晴天")
            .unwrap();
        let song = &songs[0];
        assert_eq!(song.source, "qq");
        assert_eq!(song.id, "003OUlho2HcRHC");
        assert_eq!(song.name, "晴天 (Live)");
        // 空串与空白歌手名都要过滤，分隔符是 Go 的 "、"。
        assert_eq!(song.artist, "周杰伦");
        assert_eq!(song.album, "");
        assert_eq!(song.duration, 0);
        // flac 为 0、320 为 0 → 128k 与 128kbps。
        assert_eq!(song.size, 1000);
        assert_eq!(song.bitrate, 128);
        assert_eq!(song.cover, "");
        assert_eq!(
            song.link,
            "https://y.qq.com/n/ryqq/songDetail/003OUlho2HcRHC"
        );
        assert_eq!(song.extra.get("songmid").unwrap(), "003OUlho2HcRHC");
        assert_eq!(song.extra.get("song_id").unwrap(), "97774");
        assert!(!song.extra.contains_key("album_mid"));
        assert!(!song.is_vip);
        assert!(song.url.is_empty());
    }

    #[test]
    fn search_flac_size_drives_bitrate() {
        let response = SEARCH_RESPONSE.replace("\"pay_play\": 1", "\"pay_play\": 0");
        let songs = client(&[("musics.fcg", &response)]).search("晴天").unwrap();
        let song = songs
            .iter()
            .find(|song| song.id == "0039MnYb0qxYhV")
            .unwrap();
        assert_eq!(song.size, 30_000_000);
        // 30000000*8/1000/269 = 892（整数除）。
        assert_eq!(song.bitrate, 892);
        assert_eq!(song.artist, "周杰伦");
        assert_eq!(song.album, "叶惠美");
        assert_eq!(song.extra.get("album_mid").unwrap(), "000MkMni19ClKG");
        assert_eq!(
            song.cover,
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000000MkMni19ClKG.jpg"
        );
    }

    #[test]
    fn vip_account_keeps_paid_songs() {
        let vkey = r#"{
            "code": 0,
            "login": {"code": 0},
            "vip": {"code": 0, "data": {"identity": {"vip": 1, "svip": 0}, "svip": 0}},
            "req_1": {"code": 0, "data": {"midurlinfo": []}}
        }"#;
        let songs = client_with_cookie(
            &[("musics.fcg", SEARCH_RESPONSE), ("musicu.fcg", vkey)],
            "uin=12345; qm_keyst=abc",
        )
        .search("晴天")
        .unwrap();
        assert_eq!(songs.len(), 2);
        assert!(songs.iter().any(|song| song.is_vip));
    }

    #[test]
    fn anonymous_probe_skips_network() {
        let client = client(&[("musics.fcg", SEARCH_RESPONSE)]);
        assert!(!client.is_vip_account());
    }

    #[test]
    fn search_rate_limit_error_surfaces() {
        let limited = r#"{"code": 0, "req_1": {"code": 2001, "data": {}}}"#;
        let err = client(&[("musics.fcg", limited)])
            .search("晴天")
            .err()
            .unwrap();
        assert!(
            err.contains("qq musicu search API error code: 2001"),
            "{err}"
        );
    }

    #[test]
    fn search_empty_result_is_success() {
        let empty =
            r#"{"code": 0, "req_1": {"code": 0, "data": {"body": {"song": {"list": []}}}}}"#;
        let songs = client(&[("musics.fcg", empty)]).search("不存在").unwrap();
        assert!(songs.is_empty());
    }

    #[test]
    fn search_missing_module_data_reports_go_message() {
        let broken = r#"{"code": 0, "req_1": {"code": 0}}"#;
        let err = client(&[("musics.fcg", broken)])
            .search("晴天")
            .err()
            .unwrap();
        assert!(
            err.contains("qq musicu search response missing data"),
            "{err}"
        );
    }

    #[test]
    fn playlist_search_strips_jsonp_and_https_cover() {
        let body = r#"callback({"code":0,"data":{"list":[
            {"dissid":"7664","dissname":"华语","imgurl":"http://p1.music.126.net/x.jpg","song_count":30,"listennum":99,"creator":{"name":"小编"}}
        ]}})"#;
        let playlists = client(&[("client_music_search_songlist", body)])
            .search_playlist("华语")
            .unwrap();
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists[0].id, "7664");
        assert_eq!(playlists[0].name, "华语");
        assert_eq!(playlists[0].cover, "https://p1.music.126.net/x.jpg");
        assert_eq!(playlists[0].creator, "小编");
        assert_eq!(playlists[0].song_count, 30);
    }

    #[test]
    fn playlist_search_empty_reports_no_playlists_found() {
        let body = r#"{"code":0,"data":{"list":[]}}"#;
        let err = client(&[("client_music_search_songlist", body)])
            .search_playlist("空")
            .err()
            .unwrap();
        assert_eq!(err, "no playlists found");
    }

    const PLAYLIST_RESPONSE: &str = r#"{
        "code": 0,
        "subcode": 0,
        "cdlist": [{
            "dissname": "我的歌单",
            "logo": "http://p1.music.126.net/cover.jpg",
            "nickname": "小鱼",
            "desc": "简介",
            "visitnum": 88,
            "songnum": 2,
            "songlist": [
                {
                    "songid": 97773,
                    "songname": "晴天",
                    "songmid": "0039MnYb0qxYhV",
                    "albumname": "叶惠美",
                    "albummid": "000MkMni19ClKG",
                    "interval": 269,
                    "size128": 4308949,
                    "size320": 10772363,
                    "sizeflac": 0,
                    "pay": {"payplay": 1},
                    "singer": [{"name": "周杰伦"}]
                },
                {
                    "songid": 1,
                    "songname": "第二首",
                    "songmid": "001abc",
                    "albumname": "",
                    "albummid": "",
                    "interval": 100,
                    "size128": 0,
                    "size320": 0,
                    "sizeflac": 0,
                    "pay": {"payplay": 0},
                    "singer": [{"name": "A"}, {"name": "B"}]
                }
            ]
        }]
    }"#;

    #[test]
    fn playlist_songs_map_go_fields() {
        let songs = client(&[("fcg_ucc_getcdinfo_byids_cp", PLAYLIST_RESPONSE)])
            .get_playlist_songs("7664")
            .unwrap();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].id, "0039MnYb0qxYhV");
        assert_eq!(songs[0].size, 10_772_363);
        assert_eq!(songs[0].bitrate, 320);
        assert_eq!(songs[0].artist, "周杰伦");
        assert_eq!(
            songs[0].cover,
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000000MkMni19ClKG.jpg"
        );
        assert_eq!(songs[0].extra.get("songmid").unwrap(), "0039MnYb0qxYhV");
        // 歌单映射不写 song_id / album_mid / is_vip。
        assert!(!songs[0].extra.contains_key("song_id"));
        assert!(!songs[0].extra.contains_key("album_mid"));
        assert!(!songs[0].is_vip);
        assert_eq!(songs[1].artist, "A、B");
        assert_eq!(songs[1].size, 0);
        assert_eq!(songs[1].bitrate, 128);
    }

    #[test]
    fn parse_playlist_accepts_go_link_forms() {
        let transport = FakeTransport::new(&[("fcg_ucc_getcdinfo_byids_cp", PLAYLIST_RESPONSE)]);
        let client = QqClient::with_transport(Box::new(transport.clone()), "");
        // Go 只认两种形态：路径含 "playlist" 时读 query 的 id/disstid/dissid，
        // 或者路径里出现 `playlist/<digits>`。
        for link in [
            "https://y.qq.com/n/ryqq/playlist/7664",
            "https://y.qq.com/n/ryqq/playlist/7664/",
            "https://y.qq.com/n/ryqq/playlist?disstid=7664",
            "https://y.qq.com/n/ryqq/playlist?id=7664",
            "https://i.y.qq.com/n/ryqq/playlist/7664",
        ] {
            let (playlist, songs) = client
                .parse_playlist(link)
                .unwrap_or_else(|err| panic!("{link}: {err}"));
            assert_eq!(playlist.id, "7664", "{link}");
            assert_eq!(songs.len(), 2, "{link}");
        }

        for bad in [
            "https://y.qq.com/n/ryqq/playlist/abc",
            // 路径不含 "playlist" 时 Go 不读 query。
            "https://y.qq.com/n2/m/share/details/taoge.html?id=7664",
            // 兜底正则要求数字后是 `/`、`?`、`#` 或串尾，`.html` 后缀 Go 不接受。
            "https://y.qq.com/n/ryqq/playlist/7664.html",
        ] {
            let err = client.parse_playlist(bad).err().unwrap();
            assert_eq!(err, "invalid qq playlist link", "{bad}");
        }
    }

    #[test]
    fn parse_playlist_strips_numeric_suffix_after_digits() {
        let (playlist, _) = client(&[("fcg_ucc_getcdinfo_byids_cp", PLAYLIST_RESPONSE)])
            .parse_playlist("https://y.qq.com/n/ryqq/playlist/7664?from=1")
            .unwrap();
        assert_eq!(playlist.id, "7664");
    }

    const DETAIL_RESPONSE: &str = r#"{
        "data": [{
            "id": 97773,
            "name": "晴天",
            "mid": "0039MnYb0qxYhV",
            "album": {"name": "叶惠美", "mid": "000MkMni19ClKG"},
            "singer": [{"name": "周杰伦"}],
            "interval": 269
        }]
    }"#;

    const VKEY_RESPONSE: &str = r#"{
        "code": 0,
        "req_1": {
            "code": 0,
            "data": {
                "midurlinfo": [
                    {"filename": "M5000039MnYb0qxYhV0039MnYb0qxYhV.mp3", "purl": "", "result": 104003},
                    {"filename": "M8000039MnYb0qxYhV0039MnYb0qxYhV.mp3", "purl": "", "result": 104003},
                    {"filename": "O8010039MnYb0qxYhV0039MnYb0qxYhV.ogg", "purl": "O8010039MnYb0qxYhV0039MnYb0qxYhV.ogg?vkey=ABC&guid=1", "result": 0},
                    {"filename": "F0000039MnYb0qxYhV0039MnYb0qxYhV.flac", "purl": "", "result": 104003}
                ]
            }
        }
    }"#;

    #[test]
    fn parse_song_detail_fills_download_url() {
        let song = client(&[
            ("fcg_play_single_song", DETAIL_RESPONSE),
            ("musicu.fcg", VKEY_RESPONSE),
        ])
        .parse("https://y.qq.com/n/ryqq/songDetail/0039MnYb0qxYhV")
        .unwrap();
        assert_eq!(song.id, "0039MnYb0qxYhV");
        assert_eq!(song.name, "晴天");
        assert_eq!(song.artist, "周杰伦");
        assert_eq!(song.album, "叶惠美");
        assert_eq!(song.duration, 269);
        assert_eq!(song.extra.get("song_id").unwrap(), "97773");
        assert_eq!(
            song.url,
            "https://ws.stream.qqmusic.qq.com/O8010039MnYb0qxYhV0039MnYb0qxYhV.ogg?vkey=ABC&guid=1"
        );
    }

    #[test]
    fn parse_song_by_songid_param_uses_detail_by_id() {
        let song = client(&[
            ("fcg_play_single_song", DETAIL_RESPONSE),
            ("musicu.fcg", VKEY_RESPONSE),
        ])
        .parse("https://y.qq.com/n/yqq/playsong.html?songid=97773")
        .unwrap();
        assert_eq!(song.id, "0039MnYb0qxYhV");
        assert!(song.url.contains("ws.stream.qqmusic.qq.com"));
    }

    #[test]
    fn parse_rejects_foreign_links() {
        let err = client(&[])
            .parse("https://music.163.com/song?id=1")
            .err()
            .unwrap();
        assert_eq!(err, "invalid qq music link");
    }

    #[test]
    fn download_auto_prefers_highest_available_candidate() {
        let song = Song {
            source: "qq".to_owned(),
            id: "0039MnYb0qxYhV".to_owned(),
            ..Default::default()
        };
        let url = client(&[("musicu.fcg", VKEY_RESPONSE)])
            .get_download_url(&song)
            .unwrap();
        assert!(
            url.starts_with("https://ws.stream.qqmusic.qq.com/O801"),
            "{url}"
        );
    }

    #[test]
    fn download_specific_quality_reports_unavailable() {
        let song = Song {
            source: "qq".to_owned(),
            id: "0039MnYb0qxYhV".to_owned(),
            ..Default::default()
        };
        let client = client(&[("musicu.fcg", VKEY_RESPONSE)]);
        let err = client
            .get_download_url_with_quality(&song, "lossless")
            .err()
            .unwrap();
        assert_eq!(
            err,
            "qq audio quality lossless is unavailable for this song or account"
        );
    }

    #[test]
    fn download_rejects_unknown_quality_and_foreign_source() {
        let song = Song {
            source: "qq".to_owned(),
            id: "0039MnYb0qxYhV".to_owned(),
            ..Default::default()
        };
        let client = client(&[]);
        assert_eq!(
            client
                .get_download_url_with_quality(&song, "8k")
                .err()
                .unwrap(),
            "unsupported qq audio quality: 8k"
        );

        let foreign = Song {
            source: "netease".to_owned(),
            id: "1".to_owned(),
            ..Default::default()
        };
        assert_eq!(
            client.get_download_url(&foreign).err().unwrap(),
            "source mismatch"
        );
    }

    #[test]
    fn download_auto_without_purl_reports_go_message() {
        let empty = r#"{"code":0,"req_1":{"code":0,"data":{"midurlinfo":[]}}}"#;
        let song = Song {
            source: "qq".to_owned(),
            id: "0039MnYb0qxYhV".to_owned(),
            ..Default::default()
        };
        let err = client(&[("musicu.fcg", empty)])
            .get_download_url(&song)
            .err()
            .unwrap();
        assert_eq!(err, "no valid download url found or vip required");
    }

    #[test]
    fn quality_options_come_from_purls_not_static_table() {
        let probe = r#"{
            "code": 0,
            "req_1": {"code": 0, "data": {"midurlinfo": [
                {"filename": "M500003hKob536i6FA003hKob536i6FA.mp3", "purl": "M500...mp3?vkey=1", "result": 0},
                {"filename": "O801003hKob536i6FA003hKob536i6FA.ogg", "purl": "O801...ogg?vkey=2", "result": 0}
            ]}}
        }"#;
        let options = client(&[("musicu.fcg", probe)])
            .available_quality_options()
            .unwrap();
        assert_eq!(options.len(), 2, "{options:?}");
        assert_eq!(options[0].value, AudioQuality::Ultra);
        assert_eq!(options[0].label, "超高品质");
        assert_eq!(options[0].format, "ogg");
        assert_eq!(options[0].bitrate, 640);
        assert_eq!(options[1].value, AudioQuality::Standard);
        assert_eq!(options[1].bitrate, 128);
    }

    #[test]
    fn quality_request_carries_seven_candidates_and_random_guid() {
        let transport = FakeTransport::new(&[("musicu.fcg", VKEY_RESPONSE)]);
        let client = QqClient::with_transport(Box::new(transport.clone()), "");
        let song = Song {
            source: "qq".to_owned(),
            id: "0039MnYb0qxYhV".to_owned(),
            ..Default::default()
        };
        let _ = client.get_download_url(&song);
        let call = transport.calls().pop().unwrap();
        let body: Value = serde_json::from_str(call.1.as_deref().unwrap()).unwrap();
        assert_eq!(body["req_1"]["module"], "music.vkey.GetVkey");
        assert_eq!(body["req_1"]["method"], "UrlGetVkey");
        let filenames = body["req_1"]["param"]["filename"].as_array().unwrap();
        assert_eq!(filenames.len(), 7);
        assert_eq!(filenames[0], "AI000039MnYb0qxYhV0039MnYb0qxYhV.flac");
        assert_eq!(filenames[6], "M5000039MnYb0qxYhV0039MnYb0qxYhV.mp3");
        assert_eq!(
            body["req_1"]["param"]["songtype"].as_array().unwrap().len(),
            7
        );
        let guid = body["req_1"]["param"]["guid"].as_str().unwrap();
        assert_eq!(guid.len(), 10, "{guid}");
        let guid_value: u64 = guid.parse().unwrap();
        assert!(
            (1_000_000_000..10_000_000_000).contains(&guid_value),
            "{guid}"
        );
        assert!(body.get("vip").is_none(), "匿名取链不该带会员查询服务");
    }

    #[test]
    fn quality_request_with_cookie_asks_membership() {
        let transport = FakeTransport::new(&[("musicu.fcg", VKEY_RESPONSE)]);
        let client = QqClient::with_transport(Box::new(transport.clone()), "uin=12345");
        let _ = client.probe_account();
        let call = transport.calls().pop().unwrap();
        let body: Value = serde_json::from_str(call.1.as_deref().unwrap()).unwrap();
        assert_eq!(body["vip"]["module"], "VipLogin.VipLoginInter");
        assert_eq!(body["login"]["module"], "music.UserInfo.userInfoServer");
        assert_eq!(body["comm"]["uin"], 12345);
        assert_eq!(body["req_1"]["param"]["uin"], "12345");
    }

    #[test]
    fn album_search_and_parse_map_go_fields() {
        let album_search = r#"{
            "code": 0,
            "req_1": {"code": 0, "data": {"body": {"album": {"list": [{
                "albumID": 8220,
                "albumMID": "000MkMni19ClKG",
                "albumName": "叶惠美",
                "singerName": "周杰伦",
                "publicTime": "2003-07-31",
                "song_count": 11
            }]}}}}
        }"#;
        let client = client(&[("musics.fcg", album_search)]);
        let albums = client.album().unwrap().search_album("叶惠美").unwrap();
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].id, "000MkMni19ClKG");
        assert_eq!(albums[0].creator, "周杰伦");
        assert_eq!(albums[0].song_count, 11);
        assert_eq!(albums[0].extra.get("type").unwrap(), "album");
        assert_eq!(albums[0].extra.get("publish_time").unwrap(), "2003-07-31");
    }

    #[test]
    fn album_detail_maps_songs_like_go() {
        let detail = r#"{
            "code": 0,
            "album": {"code": 0, "data": {
                "basicInfo": {"albumID": 8220, "albumMid": "000MkMni19ClKG", "albumName": "叶惠美", "publishDate": "2003-07-31", "desc": "第四张"},
                "company": {"name": "阿尔发"},
                "singer": {"singerList": [{"name": "周杰伦"}]}
            }}
        }"#;
        let songs = r#"{
            "code": 0,
            "album": {"code": 0, "data": {"totalNum": 1, "songList": [{
                "songInfo": {
                    "mid": "0039MnYb0qxYhV",
                    "name": "晴天",
                    "interval": 269,
                    "singer": [{"name": "周杰伦"}],
                    "album": {"id": 8220, "mid": "000MkMni19ClKG", "name": "叶惠美"},
                    "file": {"size_128mp3": 4308949, "size_320mp3": 10772363, "size_flac": 0},
                    "pay": {"pay_play": 1}
                }
            }]}}
        }"#;
        let client = client(&[("GetAlbumDetail", detail), ("GetAlbumSongList", songs)]);
        let (playlist, tracks) = client
            .album()
            .unwrap()
            .parse_album("https://y.qq.com/n/ryqq/albumDetail/000MkMni19ClKG")
            .unwrap();
        assert_eq!(playlist.id, "000MkMni19ClKG");
        assert_eq!(playlist.name, "叶惠美");
        assert_eq!(playlist.creator, "周杰伦");
        assert_eq!(playlist.song_count, 1);
        assert_eq!(playlist.description, "第四张");
        assert_eq!(playlist.extra.get("company").unwrap(), "阿尔发");
        assert_eq!(playlist.extra.get("album_id").unwrap(), "8220");
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "0039MnYb0qxYhV");
        assert_eq!(tracks[0].size, 10_772_363);
        assert_eq!(tracks[0].bitrate, 320);
        // 专辑曲目映射固定带 album_id / album_mid，且不标 is_vip。
        assert_eq!(tracks[0].extra.get("album_id").unwrap(), "8220");
        assert_eq!(tracks[0].extra.get("album_mid").unwrap(), "000MkMni19ClKG");
        assert!(!tracks[0].is_vip);
    }

    #[test]
    fn album_detail_reports_empty_id_and_api_code() {
        assert_eq!(
            client(&[]).get_album_songs(" ").err().unwrap(),
            "album id is empty"
        );

        let coded = client(&[(
            "GetAlbumDetail",
            r#"{"code":0,"album":{"code":1,"data":{}}}"#,
        )]);
        let err = coded.get_album_songs("000MkMni19ClKG").err().unwrap();
        assert_eq!(err, "qq album detail api error code: 1");
    }

    #[test]
    fn parse_album_extracts_mid_from_links() {
        let detail = r#"{"code":0,"album":{"code":1,"data":{}}}"#;
        let client = client(&[("musicu.fcg", detail)]);
        let err = client
            .album()
            .unwrap()
            .parse_album("https://y.qq.com/n/ryqq/albumDetail/000MkMni19ClKG")
            .err()
            .unwrap();
        assert_eq!(err, "qq album detail api error code: 1");

        let err = client
            .album()
            .unwrap()
            .parse_album("https://example.com/albumMidi")
            .err()
            .unwrap();
        assert_eq!(err, "invalid qq album link");
    }

    #[test]
    fn song_detail_request_carries_format_json() {
        // 不带 format=json 时该端点返回 HTML（200 但非 JSON），Go 固定带这个参数。
        let transport = FakeTransport::new(&[("fcg_play_single_song", DETAIL_RESPONSE)]);
        let client = QqClient::with_transport(Box::new(transport.clone()), "");
        // 匿名账号取链必然失败，这里只关心请求 URL（parse 仍返回歌曲）。
        let _ = client.parse("https://y.qq.com/n/ryqq/songDetail/0039MnYb0qxYhV");
        let url = transport
            .calls()
            .into_iter()
            .map(|(url, _)| url)
            .find(|url| url.contains("fcg_play_single_song"))
            .unwrap();
        assert!(url.contains("format=json"), "{url}");
        assert!(url.contains("songmid=0039MnYb0qxYhV"), "{url}");
    }

    #[test]
    fn jsonp_strip_only_when_detail_body_ends_with_paren() {
        // 歌单 JSON 里的封面/歌名可能含括号，宽松剥离会把它切成碎片。
        let pure = r#"{"code":0,"cdlist":[{"dissname":"晴天(现场)","songlist":[]}]}"#;
        assert_eq!(strip_jsonp_strict(pure), pure);
        assert_eq!(
            strip_jsonp_strict("MusicJsonCallback({&quot;code&quot;:0})"),
            "{&quot;code&quot;:0}"
        );
        // 搜索用 Go 的宽松版：出现括号就取中间，不要求结尾。
        assert_eq!(strip_jsonp(" cb({\"a\":1}) "), "{\"a\":1}");
    }

    #[test]
    fn query_string_sorts_like_go_values_encode() {
        assert_eq!(
            query_string(&[("b", "2"), ("a", "1"), ("c", "x y")]),
            "a=1&b=2&c=x%20y"
        );
    }

    #[test]
    fn uin_comes_from_cookie_priority() {
        assert_eq!(normalize_uin(""), "");
        // Go 的取值顺序是 wxuin 优先，与 cookie 书写顺序无关。
        assert_eq!(normalize_uin("uin=000123; wxuin=456"), "456");
        assert_eq!(normalize_uin("uin=000123"), "123");
        assert_eq!(normalize_uin("wxuin=789"), "789");
        assert_eq!(normalize_uin("uin=o00500"), "500");
    }
}
