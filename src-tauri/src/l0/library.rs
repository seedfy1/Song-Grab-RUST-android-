//! L0 音乐库纯逻辑：收藏 / 歌单 / 播放队列状态机 / 播放列表交换格式。
//!
//! 权威资料对齐（只对齐语义，不声称已接入系统服务）：
//! - MPRIS `MediaPlayer2.Player`：PlaybackStatus / LoopStatus / Shuffle / Metadata /
//!   Position(Time_In_Us) / Volume / Rate，见 https://specifications.freedesktop.org/mpris-spec/latest/Player_Interface.html
//! - Media Session API：`playbackState` = none/paused/playing、`MediaMetadata`、
//!   `setPositionState({duration, position, playbackRate})`，见 MDN Media_Session_API
//! - OpenSubsonic `getStarred`：收藏带 `starred` 时间戳，见 https://opensubsonic.github.io/docs/endpoints/getstarred/
//! - MPD protocol：stored playlist 按名称寻址、sticker 依附 song URI 的任意元数据，
//!   见 https://musicpd.org/doc/protocol/mpd.1.html
//! - XSPF v1：`playlist version="1"` + `trackList` + `track/location`，MIME application/xspf+xml，
//!   见 http://www.xspf.org/quickstart
//! - 扩展 M3U：`#EXTM3U` 头 + `#EXTINF:<秒>,<显示名>` + 资源行
//!
//! 本文件只做纯逻辑与序列化：不落盘、不发声、不联网、不引用 tauri。
//! 落盘在 L1 `library_store.rs`，命令在 L5 `music_commands.rs`。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// 曲目引用：既能指向本地已下载曲目，也能指向在线音源的候选。
/// `id` 沿用 L0 `source_catalog::route_of` 的 `<key>:<id>` 命名空间，可直接喂 L4 取链路由。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrackRef {
    /// 全局唯一键：sidecar 源为 `<key>:<上游id>`，内置两源为上游 id。
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    /// 秒；未知为 0，不伪造。
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub cover: String,
    /// 音源键（bilibili / netease / qq / ...），未知为空串。
    #[serde(default)]
    pub source: String,
    /// 上游原始 id（不带命名空间前缀），未知为空串。
    #[serde(default)]
    pub source_id: String,
    /// 可播放直链（由取链端口返回时填入）；空串表示尚未解析，不拼造 URL。
    #[serde(default)]
    pub url: String,
}

impl TrackRef {
    /// 显示名沿用 M3U `#EXTINF` 的「艺人 - 标题」惯例；缺项时不补假占位。
    pub fn display_name(&self) -> String {
        match (self.artist.trim(), self.title.trim()) {
            ("", "") => self.id.clone(),
            ("", t) => t.to_owned(),
            (a, "") => a.to_owned(),
            (a, t) => format!("{a} - {t}"),
        }
    }

    /// 能写进播放列表的 location：优先真实直链，其次上游 id（不伪造 http 地址）。
    pub fn location(&self) -> &str {
        if !self.url.is_empty() {
            &self.url
        } else if !self.source_id.is_empty() {
            &self.source_id
        } else {
            &self.id
        }
    }
}

/// 收藏项：对标 OpenSubsonic `getStarred` 的 `song[].starred`（RFC3339 时间戳字符串）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Favorite {
    pub track: TrackRef,
    pub starred_at: String,
}

/// 歌单：对标 MPD stored playlist（名称寻址 + 有序曲目序列）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    /// 封面：曲目封面 URL 或用户上传压缩后的 data URI；空串表示无封面，不伪造。
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub tracks: Vec<TrackRef>,
}

/// 收藏夹：一首曲目可以属于多个收藏夹；收藏夹之间、收藏夹与歌单互相独立。
/// 名称与封面可由用户自定义（封面同 Playlist.cover 口径）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: String,
    /// 夹内曲目以 track id 为键，天然幂等、不重复追加。
    #[serde(default)]
    pub tracks: BTreeMap<String, Favorite>,
}

pub const DEFAULT_FOLDER_ID: &str = "folder-default";
pub const DEFAULT_FOLDER_NAME: &str = "默认收藏夹";

/// 音乐库单一 JSON 根：收藏与歌单共用一个文件，避免生成每曲旁路文件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LibraryBook {
    #[serde(default = "book_version")]
    pub version: u32,
    /// 旧代次的展平收藏：仅作读取迁移输入，新结构一律写入 `folders`。
    #[serde(default)]
    pub favorites: BTreeMap<String, Favorite>,
    /// 多个收藏夹；首个（默认夹）由 `ensure_default_folder` 保证存在。
    #[serde(default)]
    pub folders: BTreeMap<String, FavoriteFolder>,
    #[serde(default)]
    pub playlists: BTreeMap<String, Playlist>,
}

fn book_version() -> u32 {
    1
}

impl LibraryBook {
    /// 新增收藏：同 id 覆盖（时间戳由调用方给），返回是否新增。
    pub fn star(&mut self, track: TrackRef, at: &str) -> bool {
        let existed = self.favorites.contains_key(&track.id);
        self.favorites.insert(
            track.id.clone(),
            Favorite {
                track,
                starred_at: at.to_owned(),
            },
        );
        !existed
    }

    pub fn unstar(&mut self, id: &str) -> bool {
        self.favorites.remove(id).is_some()
    }

    pub fn create_playlist(&mut self, id: &str, name: &str, at: &str) -> Option<Playlist> {
        if id.is_empty() || name.trim().is_empty() || self.playlists.contains_key(id) {
            return None;
        }
        let p = Playlist {
            id: id.to_owned(),
            name: name.trim().to_owned(),
            created_at: at.to_owned(),
            updated_at: at.to_owned(),
            cover: String::new(),
            tracks: Vec::new(),
        };
        self.playlists.insert(id.to_owned(), p.clone());
        Some(p)
    }

    pub fn rename_playlist(&mut self, id: &str, name: &str, at: &str) -> bool {
        let clean = name.trim();
        if clean.is_empty() {
            return false;
        }
        match self.playlists.get_mut(id) {
            Some(p) => {
                p.name = clean.to_owned();
                p.updated_at = at.to_owned();
                true
            }
            None => false,
        }
    }

    // ---------------------------------------------------------- 收藏夹（整套重做）

    /// 保证有且仅有一个默认夹；旧版展平 `favorites` 在此一次性迁入默认夹并清空。
    /// 调用方必须在任何读写 folders 前调用；返回是否发生变更。
    pub fn ensure_default_folder(&mut self, at: &str) -> bool {
        let mut changed = false;
        if !self.folders.contains_key(DEFAULT_FOLDER_ID) {
            let mut tracks = BTreeMap::new();
            for (id, fav) in std::mem::take(&mut self.favorites) {
                tracks.insert(id, fav);
            }
            self.folders.insert(
                DEFAULT_FOLDER_ID.to_owned(),
                FavoriteFolder {
                    id: DEFAULT_FOLDER_ID.to_owned(),
                    name: DEFAULT_FOLDER_NAME.to_owned(),
                    cover: String::new(),
                    is_default: true,
                    created_at: at.to_owned(),
                    updated_at: at.to_owned(),
                    tracks,
                },
            );
            changed = true;
        } else if !self.favorites.is_empty() {
            if let Some(f) = self.folders.get_mut(DEFAULT_FOLDER_ID) {
                for (id, fav) in std::mem::take(&mut self.favorites) {
                    f.tracks.entry(id).or_insert(fav);
                }
                f.updated_at = at.to_owned();
            }
            changed = true;
        }
        let has_default = self.folders.values().any(|f| f.is_default);
        if !has_default {
            if let Some(first) = self.folders.values_mut().next() {
                first.is_default = true;
                first.updated_at = at.to_owned();
                changed = true;
            }
        }
        changed
    }

    pub fn default_folder_id(&self) -> String {
        self.folders
            .values()
            .find(|f| f.is_default)
            .map(|f| f.id.clone())
            .unwrap_or_else(|| DEFAULT_FOLDER_ID.to_owned())
    }

    pub fn create_folder(&mut self, id: &str, name: &str, cover: &str, at: &str) -> Option<FavoriteFolder> {
        let clean = name.trim();
        if id.is_empty() || clean.is_empty() || self.folders.contains_key(id) {
            return None;
        }
        let f = FavoriteFolder {
            id: id.to_owned(),
            name: clean.to_owned(),
            cover: cover.to_owned(),
            is_default: false,
            created_at: at.to_owned(),
            updated_at: at.to_owned(),
            tracks: BTreeMap::new(),
        };
        self.folders.insert(id.to_owned(), f.clone());
        Some(f)
    }

    pub fn rename_folder(&mut self, id: &str, name: &str, at: &str) -> bool {
        let clean = name.trim();
        if clean.is_empty() {
            return false;
        }
        match self.folders.get_mut(id) {
            Some(f) => { f.name = clean.to_owned(); f.updated_at = at.to_owned(); true }
            None => false,
        }
    }

    pub fn set_folder_cover(&mut self, id: &str, cover: &str, at: &str) -> bool {
        match self.folders.get_mut(id) {
            Some(f) => { f.cover = cover.to_owned(); f.updated_at = at.to_owned(); true }
            None => false,
        }
    }

    /// 删除非默认夹；默认夹不可删（否则「单击收藏进默认夹」失去落点）。
    pub fn delete_folder(&mut self, id: &str) -> bool {
        match self.folders.get(id) {
            Some(f) if f.is_default => false,
            Some(_) => self.folders.remove(id).is_some(),
            None => false,
        }
    }

    /// 把曲目放进指定夹；同 id 覆盖时间戳（对标 OpenSubsonic starred 语义）。
    pub fn star_into(&mut self, folder_id: &str, track: TrackRef, at: &str) -> bool {
        match self.folders.get_mut(folder_id) {
            Some(f) => {
                let existed = f.tracks.contains_key(&track.id);
                f.tracks.insert(track.id.clone(), Favorite { track, starred_at: at.to_owned() });
                f.updated_at = at.to_owned();
                !existed
            }
            None => false,
        }
    }

    pub fn unstar_from(&mut self, folder_id: &str, track_id: &str, at: &str) -> bool {
        match self.folders.get_mut(folder_id) {
            Some(f) => {
                let removed = f.tracks.remove(track_id).is_some();
                if removed { f.updated_at = at.to_owned(); }
                removed
            }
            None => false,
        }
    }

    /// 从**所有**夹移出：红心变空心的语义（曲目不再属于任何收藏夹）。
    pub fn unstar_everywhere(&mut self, track_id: &str, at: &str) -> bool {
        let mut changed = false;
        for f in self.folders.values_mut() {
            if f.tracks.remove(track_id).is_some() {
                f.updated_at = at.to_owned();
                changed = true;
            }
        }
        changed
    }

    pub fn folder_ids_of(&self, track_id: &str) -> Vec<String> {
        self.folders
            .values()
            .filter(|f| f.tracks.contains_key(track_id))
            .map(|f| f.id.clone())
            .collect()
    }

    pub fn has_favorite_in_any_folder(&self, track_id: &str) -> bool {
        self.folders.values().any(|f| f.tracks.contains_key(track_id))
    }

    /// 展平视图（兼容 favorite_list 契约）：同曲在多个夹只返回一次，取最新 starred_at。
    pub fn all_favorites(&self) -> Vec<Favorite> {
        let mut out: BTreeMap<String, Favorite> = BTreeMap::new();
        for f in self.folders.values() {
            for (id, fav) in &f.tracks {
                match out.get(id) {
                    None => { out.insert(id.clone(), fav.clone()); }
                    Some(prev) if fav.starred_at > prev.starred_at => { out.insert(id.clone(), fav.clone()); }
                    _ => {}
                }
            }
        }
        out.into_values().collect()
    }

    pub fn set_playlist_cover(&mut self, id: &str, cover: &str, at: &str) -> bool {
        match self.playlists.get_mut(id) {
            Some(p) => { p.cover = cover.to_owned(); p.updated_at = at.to_owned(); true }
            None => false,
        }
    }

    pub fn delete_playlist(&mut self, id: &str) -> bool {
        self.playlists.remove(id).is_some()
    }

    /// 追加曲目：同 id 不重复追加（对标 MPD `playlistadd` 的幂等期望，不伪造顺序承诺）。
    pub fn add_track(&mut self, id: &str, track: TrackRef, at: &str) -> bool {
        match self.playlists.get_mut(id) {
            Some(p) if !p.tracks.iter().any(|t| t.id == track.id) => {
                p.tracks.push(track);
                p.updated_at = at.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn remove_track(&mut self, id: &str, track_id: &str, at: &str) -> bool {
        match self.playlists.get_mut(id) {
            Some(p) => {
                let before = p.tracks.len();
                p.tracks.retain(|t| t.id != track_id);
                let changed = p.tracks.len() != before;
                if changed {
                    p.updated_at = at.to_owned();
                }
                changed
            }
            None => false,
        }
    }

    pub fn reorder_tracks(&mut self, id: &str, order: &[String], at: &str) -> bool {
        match self.playlists.get_mut(id) {
            Some(p) if order.len() == p.tracks.len()
                && order.iter().collect::<BTreeSet<_>>().len() == p.tracks.len()
                && order.iter().all(|o| p.tracks.iter().any(|t| &t.id == o)) =>
            {
                let mut by_id: BTreeMap<String, TrackRef> =
                    p.tracks.drain(..).map(|t| (t.id.clone(), t)).collect();
                p.tracks = order.iter().filter_map(|o| by_id.remove(o)).collect();
                p.updated_at = at.to_owned();
                true
            }
            _ => false,
        }
    }
}

/// MPRIS `Playback_Status`：Playing / Paused / Stopped。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub enum PlaybackStatus {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// MPRIS `Loop_Status`：None / Track / Playlist。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub enum LoopStatus {
    #[default]
    None,
    Track,
    Playlist,
}

/// 播放状态机：语义对齐 MPRIS Player 属性，字段可直接映射 Media Session API。
/// 注意：这里维护的是**状态**，不是音频输出；真正发声需要播放引擎（见 docs/MUSIC_FEATURES.md）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub status: PlaybackStatus,
    pub loop_status: LoopStatus,
    pub shuffle: bool,
    /// MPRIS Volume：0.0–1.0，越界钳制；默认 1.0（正常音量）。
    pub volume: f64,
    /// MPRIS Rate：不得为 0；默认 1.0（正常速率）。
    pub rate: f64,
    /// MPRIS Position / Seeked：微秒。
    pub position_us: i64,
    pub queue: Vec<TrackRef>,
    pub index: Option<usize>,
    /// 播放历史（队列下标），供 shuffle 下 previous 回到上一首。
    pub history: Vec<usize>,
    /// shuffle 顺序（队列下标排列），只在开启/换队列时重算。
    pub shuffle_order: Vec<usize>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Stopped,
            loop_status: LoopStatus::None,
            shuffle: false,
            volume: 1.0,
            rate: 1.0,
            position_us: 0,
            queue: Vec::new(),
            index: None,
            history: Vec::new(),
            shuffle_order: Vec::new(),
        }
    }
}

impl PlayerState {
    /// Media Session `playbackState`：none / paused / playing。
    pub fn playback_state(&self) -> &'static str {
        match self.status {
            PlaybackStatus::Playing => "playing",
            PlaybackStatus::Paused => "paused",
            PlaybackStatus::Stopped => "none",
        }
    }

    /// 当前曲目（不存在时返回 None，不伪造空曲目）。
    pub fn current(&self) -> Option<&TrackRef> {
        self.index.and_then(|i| self.queue.get(i))
    }

    /// MPRIS Metadata 最小集：`mpris:trackid` 必有，xesam:* 只在有值时给出。
    /// mpris:length 单位为微秒（MPRIS 规定），由秒换算。
    pub fn metadata_map(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut m = serde_json::Map::new();
        let t = self.current();
        m.insert(
            "mpris:trackid".to_owned(),
            serde_json::Value::String(format!(
                "/org/songgrab/track/{}",
                t.map(|x| x.id.as_str()).unwrap_or("0")
            )),
        );
        if let Some(t) = t {
            for (k, v) in [
                ("xesam:title", t.title.as_str()),
                ("xesam:artist", t.artist.as_str()),
                ("xesam:album", t.album.as_str()),
                ("mpris:artUrl", t.cover.as_str()),
                ("xesam:url", t.location()),
            ] {
                if !v.is_empty() {
                    m.insert(k.to_owned(), serde_json::Value::String(v.to_owned()));
                }
            }
            if t.duration > 0.0 {
                m.insert(
                    "mpris:length".to_owned(),
                    serde_json::json!((t.duration * 1_000_000.0) as i64),
                );
            }
        }
        m
    }

    /// MediaMetadata 形状（title / artist / album / artwork[].src），供 WebView 侧接入。
    pub fn media_metadata(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut m = serde_json::Map::new();
        if let Some(t) = self.current() {
            for (k, v) in [
                ("title", t.title.as_str()),
                ("artist", t.artist.as_str()),
                ("album", t.album.as_str()),
            ] {
                if !v.is_empty() {
                    m.insert(k.to_owned(), serde_json::Value::String(v.to_owned()));
                }
            }
            if !t.cover.is_empty() {
                m.insert(
                    "artwork".to_owned(),
                    serde_json::json!([{ "src": t.cover }]),
                );
            }
        }
        m
    }

    /// `setPositionState` 入参：duration / position / playbackRate（秒）。
    /// duration 未知时返回 None，避免 TypeError（规范禁止缺失/负数/null）。
    pub fn position_state(&self) -> Option<serde_json::Map<String, serde_json::Value>> {
        let t = self.current()?;
        if t.duration <= 0.0 {
            return None;
        }
        let pos = (self.position_us as f64 / 1_000_000.0).clamp(0.0, t.duration);
        let mut m = serde_json::Map::new();
        m.insert("duration".to_owned(), serde_json::json!(t.duration));
        m.insert("position".to_owned(), serde_json::json!(pos));
        m.insert("playbackRate".to_owned(), serde_json::json!(self.rate.max(0.000_001)));
        Some(m)
    }

    pub fn set_queue(&mut self, tracks: Vec<TrackRef>, start: Option<usize>) {
        self.queue = tracks;
        self.shuffle_order = (0..self.queue.len()).collect();
        // 确定性顺序重排（旋转一格），不引入 rand crate。
        // 这不是随机洗牌，MPRIS Shuffle 只是"以其它顺序推进"；真实随机属信息不足。
        if self.shuffle && self.shuffle_order.len() > 2 {
            self.shuffle_order.rotate_left(1);
        }
        self.index = match start {
            Some(i) if i < self.queue.len() => Some(i),
            _ if self.queue.is_empty() => None,
            _ => Some(0),
        };
        self.history.clear();
        self.position_us = 0;
        self.status = if self.queue.is_empty() {
            PlaybackStatus::Stopped
        } else {
            PlaybackStatus::Playing
        };
    }

    pub fn play(&mut self) {
        if self.index.is_some() {
            self.status = PlaybackStatus::Playing;
        }
    }

    pub fn pause(&mut self) {
        if self.status == PlaybackStatus::Playing {
            self.status = PlaybackStatus::Paused;
        }
    }

    pub fn stop(&mut self) {
        self.status = PlaybackStatus::Stopped;
        self.position_us = 0;
    }

    /// 下一首：LoopStatus::Track 原地重播；Shuffle 按 shuffle_order 循环轮转；普通顺序到末尾由 Playlist 决定是否回绕。
    /// 返回切换后的下标；无下一首时返回 None（不伪造"已切歌"）。
    pub fn next_track(&mut self) -> Option<usize> {
        let cur = self.index?;
        if self.loop_status == LoopStatus::Track {
            self.position_us = 0;
            return Some(cur);
        }
        let n = self.queue.len();
        if n == 0 {
            return None;
        }
        let target = if self.shuffle && !self.shuffle_order.is_empty() {
            let pos = self.shuffle_order.iter().position(|&x| x == cur).unwrap_or(0);
            // 轮转序列是一个环：无论当前落在环的哪一位，下一首都继续走，不能在初始位置就停。
            Some(self.shuffle_order[(pos + 1) % self.shuffle_order.len()])
        } else if cur + 1 < n {
            Some(cur + 1)
        } else if self.loop_status == LoopStatus::Playlist {
            Some(0)
        } else {
            None
        };
        self.apply_target(cur, target)
    }

    /// 上一首：有历史回历史；无历史且 Shuffle 开时按 shuffle_order 环形回退（与 next_track 对称）；
    /// 否则线性回退；Playlist 循环时从末尾回绕。
    pub fn previous_track(&mut self) -> Option<usize> {
        let cur = self.index?;
        let target = if let Some(prev) = self.history.pop() {
            if prev < self.queue.len() { Some(prev) } else { None }
        } else if self.shuffle && !self.shuffle_order.is_empty() {
            // 与 next_track 的乱序推进对称：无历史时按 shuffle_order 环形回退，
            // 而不是退回线性 cur-1（那会跳出乱序序列）。
            let pos = self.shuffle_order.iter().position(|&x| x == cur).unwrap_or(0);
            let len = self.shuffle_order.len();
            Some(self.shuffle_order[(pos + len - 1) % len])
        } else if cur > 0 {
            Some(cur - 1)
        } else if self.loop_status == LoopStatus::Playlist && !self.queue.is_empty() {
            Some(self.queue.len() - 1)
        } else {
            None
        };
        match target {
            Some(i) => {
                self.index = Some(i);
                self.position_us = 0;
                if self.status == PlaybackStatus::Stopped {
                    self.status = PlaybackStatus::Playing;
                }
                Some(i)
            }
            None => {
                self.status = PlaybackStatus::Stopped;
                None
            }
        }
    }

    fn apply_target(&mut self, cur: usize, target: Option<usize>) -> Option<usize> {
        match target {
            Some(i) if i < self.queue.len() => {
                self.history.push(cur);
                self.index = Some(i);
                self.position_us = 0;
                if self.status == PlaybackStatus::Stopped {
                    self.status = PlaybackStatus::Playing;
                }
                Some(i)
            }
            _ => {
                self.status = PlaybackStatus::Stopped;
                None
            }
        }
    }

    /// MPRIS Seeked 语义：位置变化与播放状态不一致时由调用方上报；这里只更新值。
    pub fn seek(&mut self, position_us: i64) -> i64 {
        self.position_us = position_us.max(0);
        self.position_us
    }

    pub fn set_volume(&mut self, v: f64) -> f64 {
        // clamp 对 NaN 返回 NaN；非有限值归一到 1.0（正常音量），与 set_rate 对称。
        self.volume = if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 };
        self.volume
    }

    /// MPRIS Rate 不得为 0；本实现只支持 1.0。
    pub fn set_rate(&mut self, r: f64) -> f64 {
        self.rate = if r <= 0.0 || !r.is_finite() { 1.0 } else { r };
        self.rate
    }

    pub fn set_loop(&mut self, mode: LoopStatus) {
        self.loop_status = mode;
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.shuffle_order = (0..self.queue.len()).collect();
        if on && self.shuffle_order.len() > 2 {
            self.shuffle_order.rotate_left(1);
        }
    }
}

// ---------------------------------------------------------------- 交换格式（纯文本）

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// XSPF v1 导出：`playlist version="1" xmlns="http://xspf.org/ns/0/"` + trackList。
/// duration 按 XSPF 规范用毫秒；location 用 TrackRef::location()，不拼造 http 地址。
pub fn to_xspf(title: &str, tracks: &[TrackRef]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str("<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n");
    if !title.trim().is_empty() {
        s.push_str(&format!("  <title>{}</title>\n", xml_escape(title.trim())));
    }
    s.push_str("  <trackList>\n");
    for t in tracks {
        s.push_str("    <track>\n");
        s.push_str(&format!(
            "      <location>{}</location>\n",
            xml_escape(t.location())
        ));
        if !t.title.is_empty() {
            s.push_str(&format!("      <title>{}</title>\n", xml_escape(&t.title)));
        }
        if !t.artist.is_empty() {
            s.push_str(&format!("      <creator>{}</creator>\n", xml_escape(&t.artist)));
        }
        if !t.album.is_empty() {
            s.push_str(&format!("      <album>{}</album>\n", xml_escape(&t.album)));
        }
        if t.duration > 0.0 {
            s.push_str(&format!(
                "      <duration>{}</duration>\n",
                (t.duration * 1000.0) as u64
            ));
        }
        if !t.cover.is_empty() {
            s.push_str(&format!("      <image>{}</image>\n", xml_escape(&t.cover)));
        }
        s.push_str("    </track>\n");
    }
    s.push_str("  </trackList>\n</playlist>\n");
    s
}

/// XSPF 最小子集解析：只识别 `<track>` 块内扁平元素，不引入 XML crate。
/// 命名空间、扩展节点、嵌套 meta 属信息不足，见 docs/MUSIC_FEATURES.md。
pub fn parse_xspf(text: &str) -> Vec<TrackRef> {
    let mut out = Vec::new();
    for block in text.split("<track>").skip(1) {
        let block = block.split("</track>").next().unwrap_or("");
        let tag = |name: &str| -> String {
            let open = format!("<{name}>");
            let close = format!("</{name}>");
            match (block.find(&open), block.find(&close)) {
                (Some(a), Some(b)) if b > a => {
                    xml_unescape(&block[a + open.len()..b]).trim().to_owned()
                }
                _ => String::new(),
            }
        };
        let location = tag("location");
        if location.is_empty() {
            continue;
        }
        let duration_ms = tag("duration").parse::<f64>().unwrap_or(0.0);
        let mut t = TrackRef {
            id: location.clone(),
            title: tag("title"),
            artist: tag("creator"),
            album: tag("album"),
            duration: duration_ms / 1000.0,
            cover: tag("image"),
            ..Default::default()
        };
        if location.starts_with("http://") || location.starts_with("https://") {
            t.url = location;
        }
        out.push(t);
    }
    out
}

/// 扩展 M3U（UTF-8 / M3U8 文本播放列表）导出。
/// 注意：这里指"UTF-8 编码的 M3U 播放列表"，不是 HLS 的 m3u8 索引格式，二者常被混称。
pub fn to_m3u8(tracks: &[TrackRef]) -> String {
    let mut s = String::from("#EXTM3U\n");
    for t in tracks {
        let secs = if t.duration > 0.0 { t.duration as i64 } else { -1 };
        s.push_str(&format!("#EXTINF:{},{}\n", secs, t.display_name().replace('\n', " ")));
        s.push_str(t.location());
        s.push('\n');
    }
    s
}

/// 扩展 M3U / M3U8 文本播放列表解析：只取 #EXTINF 行 + 紧随的资源行。
pub fn parse_m3u8(text: &str) -> Vec<TrackRef> {
    let mut out: Vec<TrackRef> = Vec::new();
    let mut pending: Option<(f64, String)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("#EXTM3U") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (secs, name) = match rest.split_once(',') {
                Some((a, b)) => (a.trim().parse::<f64>().unwrap_or(-1.0), b.trim().to_owned()),
                None => (-1.0, String::new()),
            };
            pending = Some((secs.max(0.0), name));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (duration, display) = pending.take().unwrap_or((0.0, String::new()));
        let (artist, title) = match display.split_once(" - ") {
            Some((a, b)) => (a.trim().to_owned(), b.trim().to_owned()),
            None => (String::new(), display.clone()),
        };
        let mut t = TrackRef {
            id: line.to_owned(),
            title,
            artist,
            duration,
            ..Default::default()
        };
        if line.starts_with("http://") || line.starts_with("https://") {
            t.url = line.to_owned();
        }
        out.push(t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, title: &str) -> TrackRef {
        TrackRef {
            id: id.to_owned(),
            title: title.to_owned(),
            artist: "周杰伦".to_owned(),
            duration: 215.5,
            ..Default::default()
        }
    }

    #[test]
    fn playback_state_matches_media_session() {
        let mut p = PlayerState::default();
        assert_eq!(p.playback_state(), "none");
        p.set_queue(vec![t("1", "晴天")], None);
        assert_eq!(p.playback_state(), "playing");
        p.pause();
        assert_eq!(p.playback_state(), "paused");
    }

    #[test]
    fn next_respects_none_track_playlist_loop() {
        let mut p = PlayerState::default();
        p.set_queue(vec![t("1", "a"), t("2", "b")], None);
        assert_eq!(p.next_track(), Some(1));
        assert_eq!(p.next_track(), None, "None 到末尾停止");
        p.set_loop(LoopStatus::Playlist);
        p.set_queue(vec![t("1", "a"), t("2", "b")], None);
        assert_eq!(p.next_track(), Some(1));
        assert_eq!(p.next_track(), Some(0), "Playlist 回绕");
        p.set_loop(LoopStatus::Track);
        assert_eq!(p.next_track(), Some(0), "Track 原地重播");
        assert_eq!(p.position_us, 0);
    }

    #[test]
    fn shuffle_rotation_cycles_from_any_start_index() {
        let mut p = PlayerState::default();
        p.set_shuffle(true);
        p.set_queue(vec![t("1", "a"), t("2", "b"), t("3", "c")], None);
        assert_eq!(p.next_track(), Some(1));
        assert_eq!(p.next_track(), Some(2));
        assert_eq!(p.next_track(), Some(0));
        assert_eq!(p.next_track(), Some(1), "轮转回到起点后继续，不能因初始下标在轮转末位就停");

        p.set_queue(vec![t("1", "a"), t("2", "b"), t("3", "c")], None);
        assert_eq!(p.next_track(), Some(1));
        p.set_shuffle(true);
        assert_eq!(p.next_track(), Some(2));
        assert_eq!(p.next_track(), Some(0));
        assert_eq!(p.next_track(), Some(1), "中途开启确定性轮转也应遍历整队并循环");
        assert_eq!(p.previous_track(), Some(0), "上一首仍优先回历史");
    }

    #[test]
    fn previous_uses_history_then_linear() {
        let mut p = PlayerState::default();
        p.set_queue(vec![t("1", "a"), t("2", "b"), t("3", "c")], None);
        assert_eq!(p.next_track(), Some(1));
        assert_eq!(p.next_track(), Some(2));
        assert_eq!(p.previous_track(), Some(1), "回到历史");
        assert_eq!(p.previous_track(), Some(0), "继续沿历史回退");
    }

    #[test]
    fn volume_rate_seek_clamped() {
        let mut p = PlayerState::default();
        assert_eq!(p.set_volume(-1.0), 0.0);
        assert_eq!(p.set_volume(3.0), 1.0);
        assert_eq!(p.set_volume(f64::NAN), 1.0, "NaN 不得污染音量");
        assert_eq!(p.set_rate(0.0), 1.0);
        assert_eq!(p.seek(-50), 0);
    }

    #[test]
    fn metadata_uses_microseconds_and_xesam_keys() {
        let mut p = PlayerState::default();
        p.set_queue(vec![t("netease:3416268491", "晴天")], None);
        let m = p.metadata_map();
        assert!(m.contains_key("mpris:trackid"));
        assert_eq!(m.get("xesam:title").and_then(|v| v.as_str()), Some("晴天"));
        assert_eq!(m.get("mpris:length").and_then(|v| v.as_i64()), Some(215_500_000));
    }

    #[test]
    fn position_state_omits_unknown_duration() {
        let mut p = PlayerState { rate: 1.0, ..PlayerState::default() };
        assert!(p.position_state().is_none(), "无当前曲目");
        p.set_queue(vec![t("1", "a")], None);
        p.seek(2_000_000);
        let st = p.position_state().expect("duration known");
        assert_eq!(st.get("position").and_then(|v| v.as_f64()), Some(2.0));
        assert_eq!(st.get("playbackRate").and_then(|v| v.as_f64()), Some(1.0));
        let mut unknown = t("2", "b");
        unknown.duration = 0.0;
        p.set_queue(vec![unknown], None);
        assert!(p.position_state().is_none(), "duration 未知不得上报");
    }

    #[test]
    fn xspf_roundtrip_keeps_order_and_duration() {
        let tracks = vec![t("a", "晴天"), t("b", "星河万里")];
        let text = to_xspf("我的歌单", &tracks);
        assert!(text.contains("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(text.contains("version=\"1\" xmlns=\"http://xspf.org/ns/0/\""));
        assert!(text.contains("<trackList>"));
        assert!(text.contains("<duration>215500</duration>"));
        let back = parse_xspf(&text);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].title, "晴天");
        assert_eq!(back[1].title, "星河万里");
        assert!((back[0].duration - 215.5).abs() < 0.01);
    }

    #[test]
    fn m3u8_roundtrip_parse() {
        let tracks = vec![t("a", "晴天"), t("b", "星河万里")];
        let text = to_m3u8(&tracks);
        assert!(text.starts_with("#EXTM3U\n"));
        assert!(text.contains("#EXTINF:215,周杰伦 - 晴天"));
        let back = parse_m3u8(&text);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].artist, "周杰伦");
        assert_eq!(back[0].title, "晴天");
    }

    #[test]
    fn book_star_unstar_and_playlist_ops() {
        let mut book = LibraryBook::default();
        assert!(book.star(t("a", "晴天"), "2026-12-25T00:00:00Z"));
        assert!(!book.star(t("a", "晴天"), "2026-12-26T00:00:00Z"), "同 id 覆盖");
        assert_eq!(book.favorites.len(), 1);
        let p = book.create_playlist("pl1", "  通勤  ", "2026-12-25T00:00:00Z").expect("create");
        assert_eq!(p.name, "通勤");
        assert!(book.create_playlist("pl1", "重复", "x").is_none());
        assert!(book.add_track("pl1", t("a", "晴天"), "t2"));
        assert!(!book.add_track("pl1", t("a", "晴天"), "t3"), "不重复追加");
        assert_eq!(book.playlists["pl1"].tracks.len(), 1);
        assert!(book.remove_track("pl1", "a", "t4"));
        assert!(book.rename_playlist("pl1", "夜里", "t5"));
        assert!(book.delete_playlist("pl1"));
        assert!(book.unstar("a"));
    }

    #[test]
    fn book_reorder_tracks_requires_exact_permutation() {
        let mut book = LibraryBook::default();
        book.create_playlist("pl1", "通勤", "t0").expect("create");
        book.add_track("pl1", t("a", "甲"), "t1");
        book.add_track("pl1", t("b", "乙"), "t2");
        book.add_track("pl1", t("c", "丙"), "t3");
        assert!(!book.reorder_tracks("pl1", &["c".into(), "c".into(), "a".into()], "t4"), "重复 id 拒绝");
        assert!(!book.reorder_tracks("pl1", &["c".into(), "a".into()], "t4"), "少项拒绝");
        assert!(!book.reorder_tracks("pl1", &["c".into(), "a".into(), "z".into()], "t4"), "未知 id 拒绝");
        assert!(!book.reorder_tracks("missing", &["a".into()], "t4"), "歌单不存在拒绝");
        assert!(book.reorder_tracks("pl1", &["c".into(), "a".into(), "b".into()], "t5"));
        let ids: Vec<&str> = book.playlists["pl1"].tracks.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "a", "b"]);
        assert_eq!(book.playlists["pl1"].updated_at, "t5");
    }
}
