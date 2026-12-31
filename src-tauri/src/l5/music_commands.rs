//! L5 音乐功能命令层：在线播放会话 / 收藏 / 歌单 / 播放列表交换。
//!
//! 薄封装：参数校验 → 经 State 取 L0/L1/L2 实例 → 返回统一 DTO 或 CommandOutcome。
//! 不直接调 L1 适配器取链（走 L2 `LinkResolver` trait）、不发声、不碰窗口、不改前端。
//! 前端 `src/player.js` 已接入这些命令；`stream_proxy` 只读取 L6 装配的全局代理状态，
//! 不经 L1 适配器取链，不违反 L5 分层。
//! 契约全文见 docs/PLAYER_CONTRACT.md，标准对齐见 docs/MUSIC_FEATURES.md。

use serde::Serialize;
use tauri::State;

use crate::l0::library::{
    parse_m3u8, parse_xspf, to_m3u8, to_xspf, Favorite, FavoriteFolder, LoopStatus,
    PlaybackStatus, PlayerState, Playlist, TrackRef,
};
use crate::l1::library_store::check_import_text;
use crate::l2::traits::LinkResolver;
use crate::l5::outcome::CommandOutcome;
use crate::AppState;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn guard<'a>(state: &'a State<'_, AppState>) -> std::sync::MutexGuard<'a, PlayerState> {
    state
        .player
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---------------------------------------------------------------- 返回 DTO

/// 本地回环流代理的装配态。未启动时 ok=false，调用方须如实退回原直链，不伪造可用 URL。
#[derive(Debug, Clone, Serialize)]
pub struct StreamProxyDto {
    pub ok: bool,
    pub base: String,
    pub token: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerSnapshot {
    /// MPRIS PlaybackStatus：Playing / Paused / Stopped
    #[serde(rename = "playbackStatus")]
    pub playback_status: PlaybackStatus,
    /// Media Session playbackState：none / paused / playing
    #[serde(rename = "playbackState")]
    pub playback_state: &'static str,
    #[serde(rename = "loopStatus")]
    pub loop_status: LoopStatus,
    pub shuffle: bool,
    pub volume: f64,
    pub rate: f64,
    #[serde(rename = "positionUs")]
    pub position_us: i64,
    pub index: Option<usize>,
    #[serde(rename = "queueLength")]
    pub queue_length: usize,
    pub current: Option<TrackRef>,
    /// MPRIS Metadata 最小集
    pub metadata: serde_json::Map<String, serde_json::Value>,
    /// MediaMetadata 形状（title/artist/album/artwork）
    #[serde(rename = "mediaMetadata")]
    pub media_metadata: serde_json::Map<String, serde_json::Value>,
    /// setPositionState 入参；duration 未知时为 null
    #[serde(rename = "positionState")]
    pub position_state: Option<serde_json::Map<String, serde_json::Value>>,
}

impl PlayerSnapshot {
    fn of(p: &PlayerState) -> Self {
        Self {
            playback_status: p.status,
            playback_state: p.playback_state(),
            loop_status: p.loop_status,
            shuffle: p.shuffle,
            volume: p.volume,
            rate: p.rate,
            position_us: p.position_us,
            index: p.index,
            queue_length: p.queue.len(),
            current: p.current().cloned(),
            metadata: p.metadata_map(),
            media_metadata: p.media_metadata(),
            position_state: p.position_state(),
        }
    }
}

/// 取链结果 DTO：字段与 L2 `ResolvedLink` 一一对应，不增不减。
#[derive(Debug, Clone, Serialize)]
pub struct ResolvedLinkDto {
    pub url: String,
    pub ext: String,
    pub bitrate: u32,
    pub level: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LyricsOutcome {
    pub ok: bool,
    pub id: String,
    /// LRC 原文；无歌词时为空串（不伪造"暂无歌词"文案）
    pub lyrics: String,
    #[serde(rename = "hasLyrics")]
    pub has_lyrics: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistText {
    pub ok: bool,
    pub id: String,
    pub name: String,
    pub format: &'static str,
    pub text: String,
    #[serde(rename = "trackCount")]
    pub track_count: usize,
}

/// Media Session API 对接面（playbackState / MediaMetadata / setPositionState）。
#[derive(Debug, Clone, Serialize)]
pub struct MediaSessionDto {
    #[serde(rename = "playbackState")]
    pub playback_state: &'static str,
    pub metadata: serde_json::Map<String, serde_json::Value>,
    #[serde(rename = "positionState")]
    pub position_state: Option<serde_json::Map<String, serde_json::Value>>,
}

/// MPRIS MediaPlayer2.Player 属性子集 + Can* 能力位。
#[derive(Debug, Clone, Serialize)]
pub struct MprisDto {
    #[serde(rename = "PlaybackStatus")]
    pub playback_status: &'static str,
    #[serde(rename = "LoopStatus")]
    pub loop_status: &'static str,
    #[serde(rename = "Shuffle")]
    pub shuffle: bool,
    #[serde(rename = "Volume")]
    pub volume: f64,
    #[serde(rename = "Rate")]
    pub rate: f64,
    #[serde(rename = "Position")]
    pub position: i64,
    #[serde(rename = "Metadata")]
    pub metadata: serde_json::Map<String, serde_json::Value>,
    #[serde(rename = "CanControl")]
    pub can_control: bool,
    #[serde(rename = "CanGoNext")]
    pub can_go_next: bool,
    #[serde(rename = "CanGoPrevious")]
    pub can_go_previous: bool,
    #[serde(rename = "CanSeek")]
    pub can_seek: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryStats {
    pub favorites: usize,
    /// 收藏夹数量（含默认夹）。
    pub folders: usize,
    pub playlists: usize,
    pub tracks: usize,
    /// 落盘文件路径（不含凭证）
    pub path: String,
}

// ---------------------------------------------------------------- 在线播放会话

#[tauri::command]
pub fn player_state(state: State<'_, AppState>) -> PlayerSnapshot {
    PlayerSnapshot::of(&guard(&state))
}

#[tauri::command]
pub fn player_set_queue(
    state: State<'_, AppState>,
    tracks: Vec<TrackRef>,
    start: Option<usize>,
) -> CommandOutcome {
    let n = tracks.len();
    guard(&state).set_queue(tracks, start);
    CommandOutcome::ok("player_set_queue", format!("播放队列已装载 {n} 首（由 WebView 播放器输出音频）"))
}

#[tauri::command]
pub fn player_play(state: State<'_, AppState>) -> CommandOutcome {
    guard(&state).play();
    CommandOutcome::ok("player_play", "播放状态已置为 Playing（由 WebView 播放器输出音频）")
}

#[tauri::command]
pub fn player_pause(state: State<'_, AppState>) -> CommandOutcome {
    guard(&state).pause();
    CommandOutcome::ok("player_pause", "播放状态已置为 Paused（由 WebView 播放器暂停音频）")
}

#[tauri::command]
pub fn player_stop(state: State<'_, AppState>) -> CommandOutcome {
    guard(&state).stop();
    CommandOutcome::ok("player_stop", "播放状态已置为 Stopped 且位置归零")
}

#[tauri::command]
pub fn player_next(state: State<'_, AppState>) -> CommandOutcome {
    let out = guard(&state).next_track();
    match out {
        Some(i) => CommandOutcome::ok("player_next", format!("已切到队列第 {i} 首")),
        None => CommandOutcome::failed("player_next", "队列已到末尾且未开启循环"),
    }
}

#[tauri::command]
pub fn player_prev(state: State<'_, AppState>) -> CommandOutcome {
    let out = guard(&state).previous_track();
    match out {
        Some(i) => CommandOutcome::ok("player_prev", format!("已回到队列第 {i} 首")),
        None => CommandOutcome::failed("player_prev", "没有可回退的曲目"),
    }
}

#[tauri::command]
pub fn player_seek(state: State<'_, AppState>, position_us: i64) -> CommandOutcome {
    let at = guard(&state).seek(position_us);
    CommandOutcome::ok("player_seek", format!("位置已置为 {at} 微秒（MPRIS Seeked 语义）"))
}

#[tauri::command]
pub fn player_set_volume(state: State<'_, AppState>, volume: f64) -> CommandOutcome {
    let v = guard(&state).set_volume(volume);
    CommandOutcome::ok("player_set_volume", format!("音量已钳制并置为 {v}"))
}

#[tauri::command]
pub fn player_set_rate(state: State<'_, AppState>, rate: f64) -> CommandOutcome {
    let r = guard(&state).set_rate(rate);
    CommandOutcome::ok("player_set_rate", format!("速率已记录为 {r}（由 WebView 播放器的 playbackRate 执行）"))
}

/// 循环模式：none / track / playlist，对齐 MPRIS Loop_Status。
#[tauri::command]
pub fn player_set_repeat(state: State<'_, AppState>, mode: String) -> Result<CommandOutcome, String> {
    let m = match mode.to_ascii_lowercase().as_str() {
        "none" => LoopStatus::None,
        "track" => LoopStatus::Track,
        "playlist" => LoopStatus::Playlist,
        _ => return Err("循环模式只接受 none / track / playlist".to_owned()),
    };
    guard(&state).set_loop(m);
    Ok(CommandOutcome::ok("player_set_repeat", format!("循环模式已置为 {mode}")))
}

#[tauri::command]
pub fn player_set_shuffle(state: State<'_, AppState>, enabled: bool) -> CommandOutcome {
    guard(&state).set_shuffle(enabled);
    CommandOutcome::ok(
        "player_set_shuffle",
        format!("Shuffle 已置为 {enabled}（确定性顺序重排，非随机洗牌）"),
    )
}

/// 在线播放的关键一步：把曲目 id 交给既有 L4 多源取链路由，换回可播放直链。
/// 不新增网络栈、不复制档位阶梯；失败原样上抛 L0 AppError 的脱敏消息。
#[tauri::command]
pub fn player_resolve(
    state: State<'_, AppState>,
    id: String,
    quality: Option<String>,
) -> Result<ResolvedLinkDto, String> {
    let r = state
        .linker
        .resolve_link(&id, quality.as_deref())
        .map_err(err)?;
    Ok(ResolvedLinkDto {
        url: r.url,
        ext: r.ext,
        bitrate: r.bitrate,
        level: r.level,
        expires_at: r.expires_at,
    })
}

/// 在线歌词：走同一多源路由的 lyrics（网易已由 l1/netease_lyrics.rs 接线）。
#[tauri::command]
pub fn player_lyrics(state: State<'_, AppState>, id: String) -> Result<LyricsOutcome, String> {
    let text = state.linker.lyrics(&id).map_err(err)?;
    let lyrics = text.unwrap_or_default();
    Ok(LyricsOutcome {
        ok: true,
        id,
        has_lyrics: !lyrics.is_empty(),
        lyrics,
    })
}

/// 系统媒体控制对接面：一次性给出 Media Session / MPRIS 所需的三块数据。
/// 是否真正注册到 SMTC / MPRIS / Media Session 属于平台层，信息不足，未实现。
#[tauri::command]
pub fn player_media_session(state: State<'_, AppState>) -> MediaSessionDto {
    let p = guard(&state);
    MediaSessionDto {
        playback_state: p.playback_state(),
        metadata: p.media_metadata(),
        position_state: p.position_state(),
    }
}

#[tauri::command]
pub fn player_mpris(state: State<'_, AppState>) -> MprisDto {
    let p = guard(&state);
    MprisDto {
        playback_status: match p.status {
            PlaybackStatus::Playing => "Playing",
            PlaybackStatus::Paused => "Paused",
            PlaybackStatus::Stopped => "Stopped",
        },
        loop_status: match p.loop_status {
            LoopStatus::None => "None",
            LoopStatus::Track => "Track",
            LoopStatus::Playlist => "Playlist",
        },
        shuffle: p.shuffle,
        volume: p.volume,
        rate: p.rate,
        position: p.position_us,
        metadata: p.metadata_map(),
        can_control: true,
        can_go_next: p
            .index
            .map(|i| i + 1 < p.queue.len() || p.loop_status == LoopStatus::Playlist)
            .unwrap_or(false),
        can_go_previous: p
            .index
            .map(|i| i > 0 || !p.history.is_empty())
            .unwrap_or(false),
        can_seek: p.current().map(|t| t.duration > 0.0).unwrap_or(false),
    }
}

// ---------------------------------------------------------------- 收藏（对标 OpenSubsonic getStarred）

#[tauri::command]
pub fn favorite_add(state: State<'_, AppState>, track: TrackRef) -> Result<CommandOutcome, String> {
    let added = state.library.add_favorite(track).map_err(err)?;
    Ok(CommandOutcome::ok(
        "favorite_add",
        if added { "已加入收藏" } else { "收藏已存在，时间戳已更新" },
    ))
}

#[tauri::command]
pub fn favorite_remove(state: State<'_, AppState>, id: String) -> Result<CommandOutcome, String> {
    let ok = state.library.remove_favorite(&id).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("favorite_remove", "已取消收藏")
    } else {
        CommandOutcome::failed("favorite_remove", "该曲目不在收藏中")
    })
}

#[tauri::command]
pub fn favorite_list(state: State<'_, AppState>) -> Vec<Favorite> {
    state.library.favorites()
}

#[tauri::command]
pub fn favorite_has(state: State<'_, AppState>, id: String) -> bool {
    state.library.has_favorite(&id)
}

// ---------------------------------------------------------------- 多收藏夹（整套重做）
// 一首曲目可以属于多个收藏夹；红心 = 属于至少一个夹；单击红心 = 从所有夹移出。
// 长按弹窗用 collection_folder_list / favorite_folders_of / favorite_add_to 完成选夹。

#[tauri::command]
pub fn collection_folder_list(state: State<'_, AppState>) -> Vec<FavoriteFolder> {
    state.library.folders()
}

#[tauri::command]
pub fn collection_folder_create(
    state: State<'_, AppState>,
    name: String,
    cover: Option<String>,
) -> Result<FavoriteFolder, String> {
    state
        .library
        .create_folder(&name, cover.as_deref().unwrap_or(""))
        .map_err(err)?
        .ok_or_else(|| "收藏夹名为空或 id 冲突".to_owned())
}

#[tauri::command]
pub fn collection_folder_rename(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<CommandOutcome, String> {
    let ok = state.library.rename_folder(&id, &name).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("collection_folder_rename", "收藏夹已重命名")
    } else {
        CommandOutcome::failed("collection_folder_rename", "收藏夹不存在或名称为空")
    })
}

#[tauri::command]
pub fn collection_folder_delete(
    state: State<'_, AppState>,
    id: String,
) -> Result<CommandOutcome, String> {
    let ok = state.library.delete_folder(&id).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("collection_folder_delete", "收藏夹已删除")
    } else {
        CommandOutcome::failed("collection_folder_delete", "默认收藏夹不可删除，或收藏夹不存在")
    })
}

#[tauri::command]
pub fn collection_folder_set_cover(
    state: State<'_, AppState>,
    id: String,
    cover: String,
) -> Result<CommandOutcome, String> {
    let ok = state.library.set_folder_cover(&id, &cover).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("collection_folder_set_cover", "收藏夹封面已更新")
    } else {
        CommandOutcome::failed("collection_folder_set_cover", "收藏夹不存在")
    })
}

#[tauri::command]
pub fn favorite_add_to(
    state: State<'_, AppState>,
    track: TrackRef,
    folder_id: String,
) -> Result<CommandOutcome, String> {
    let ok = state.library.add_favorite_to(&folder_id, track).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("favorite_add_to", "曲目已加入该收藏夹")
    } else {
        CommandOutcome::failed("favorite_add_to", "收藏夹不存在或曲目已在该夹中")
    })
}

#[tauri::command]
pub fn favorite_remove_from(
    state: State<'_, AppState>,
    id: String,
    folder_id: String,
) -> Result<CommandOutcome, String> {
    let ok = state.library.remove_favorite_from(&folder_id, &id).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("favorite_remove_from", "曲目已从该收藏夹移出")
    } else {
        CommandOutcome::failed("favorite_remove_from", "收藏夹或曲目不存在")
    })
}

#[tauri::command]
pub fn favorite_folders_of(state: State<'_, AppState>, id: String) -> Vec<String> {
    state.library.folder_ids_of(&id)
}

// ---------------------------------------------------------------- 歌单（对标 MPD stored playlist）

#[tauri::command]
pub fn playlist_create(state: State<'_, AppState>, name: String) -> Result<Playlist, String> {
    state
        .library
        .create_playlist(&name)
        .map_err(err)?
        .ok_or_else(|| "歌单名为空或 id 冲突".to_owned())
}

/// 整套重做后的建单：名称 + 封面（曲目封面或用户上传压缩图），默认为空库。
#[tauri::command]
pub fn playlist_create_with(
    state: State<'_, AppState>,
    name: String,
    cover: Option<String>,
) -> Result<Playlist, String> {
    state
        .library
        .create_playlist_with_cover(&name, cover.as_deref().unwrap_or(""))
        .map_err(err)?
        .ok_or_else(|| "歌单名为空或 id 冲突".to_owned())
}

#[tauri::command]
pub fn playlist_set_cover(
    state: State<'_, AppState>,
    id: String,
    cover: String,
) -> Result<CommandOutcome, String> {
    let ok = state.library.set_playlist_cover(&id, &cover).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("playlist_set_cover", "歌单封面已更新")
    } else {
        CommandOutcome::failed("playlist_set_cover", "歌单不存在")
    })
}

#[tauri::command]
pub fn playlist_rename(state: State<'_, AppState>, id: String, name: String) -> Result<CommandOutcome, String> {
    let ok = state.library.rename_playlist(&id, &name).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("playlist_rename", "歌单已重命名")
    } else {
        CommandOutcome::failed("playlist_rename", "歌单不存在或名称为空")
    })
}

#[tauri::command]
pub fn playlist_delete(state: State<'_, AppState>, id: String) -> Result<CommandOutcome, String> {
    let ok = state.library.delete_playlist(&id).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("playlist_delete", "歌单已删除")
    } else {
        CommandOutcome::failed("playlist_delete", "歌单不存在")
    })
}

#[tauri::command]
pub fn playlist_add_track(state: State<'_, AppState>, id: String, track: TrackRef) -> Result<CommandOutcome, String> {
    let ok = state.library.add_track(&id, track).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("playlist_add_track", "曲目已加入歌单")
    } else {
        CommandOutcome::failed("playlist_add_track", "歌单不存在或曲目已存在")
    })
}

#[tauri::command]
pub fn playlist_remove_track(state: State<'_, AppState>, id: String, track_id: String) -> Result<CommandOutcome, String> {
    let ok = state.library.remove_track(&id, &track_id).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("playlist_remove_track", "曲目已移出歌单")
    } else {
        CommandOutcome::failed("playlist_remove_track", "歌单或曲目不存在")
    })
}

#[tauri::command]
pub fn playlist_reorder(state: State<'_, AppState>, id: String, order: Vec<String>) -> Result<CommandOutcome, String> {
    let ok = state.library.reorder_tracks(&id, &order).map_err(err)?;
    Ok(if ok {
        CommandOutcome::ok("playlist_reorder", "歌单曲目顺序已更新")
    } else {
        CommandOutcome::failed("playlist_reorder", "歌单不存在或顺序与曲目不一致")
    })
}

#[tauri::command]
pub fn playlist_list(state: State<'_, AppState>) -> Vec<Playlist> {
    state.library.playlists()
}

#[tauri::command]
pub fn playlist_detail(state: State<'_, AppState>, id: String) -> Option<Playlist> {
    state.library.playlist(&id)
}

/// 歌单送播放队列：对标 SMTC 的 MediaPlaybackList（把列表交给播放器）。
#[tauri::command]
pub fn playlist_to_queue(state: State<'_, AppState>, id: String, start: Option<usize>) -> Result<CommandOutcome, String> {
    let p = state
        .library
        .playlist(&id)
        .ok_or_else(|| "歌单不存在".to_owned())?;
    let n = p.tracks.len();
    guard(&state).set_queue(p.tracks, start);
    Ok(CommandOutcome::ok(
        "playlist_to_queue",
        format!("歌单「{}」已装入播放队列（{n} 首）", p.name),
    ))
}

// ---------------------------------------------------------------- 交换格式（XSPF v1 / 扩展 M3U）

fn playlist_text(state: &State<'_, AppState>, id: &str, format: &'static str) -> Result<PlaylistText, String> {
    let p = state.library.playlist(id).ok_or_else(|| "歌单不存在".to_owned())?;
    let text = match format {
        "xspf" => to_xspf(&p.name, &p.tracks),
        _ => to_m3u8(&p.tracks),
    };
    Ok(PlaylistText {
        ok: true,
        id: p.id,
        name: p.name,
        format,
        text,
        track_count: p.tracks.len(),
    })
}

#[tauri::command]
pub fn playlist_export_xspf(state: State<'_, AppState>, id: String) -> Result<PlaylistText, String> {
    playlist_text(&state, &id, "xspf")
}

#[tauri::command]
pub fn playlist_export_m3u8(state: State<'_, AppState>, id: String) -> Result<PlaylistText, String> {
    playlist_text(&state, &id, "m3u8")
}

fn import_playlist(state: &State<'_, AppState>, name: &str, text: &str, format: &'static str) -> Result<Playlist, String> {
    check_import_text(text).map_err(err)?;
    let tracks = match format {
        "xspf" => parse_xspf(text),
        _ => parse_m3u8(text),
    };
    state
        .library
        .create_playlist_with_tracks(name, tracks)
        .map_err(err)?
        .ok_or_else(|| "歌单名为空或创建失败".to_owned())
}

#[tauri::command]
pub fn playlist_import_xspf(state: State<'_, AppState>, name: String, text: String) -> Result<Playlist, String> {
    import_playlist(&state, &name, &text, "xspf")
}

#[tauri::command]
pub fn playlist_import_m3u8(state: State<'_, AppState>, name: String, text: String) -> Result<Playlist, String> {
    import_playlist(&state, &name, &text, "m3u8")
}

// ---------------------------------------------------------------- 库状态

#[tauri::command]
pub fn library_stats(state: State<'_, AppState>) -> LibraryStats {
    let (favorites, folders, playlists, tracks) = state.library.stats();
    LibraryStats {
        favorites,
        folders,
        playlists,
        tracks,
        path: state.library.path().to_string_lossy().into_owned(),
    }
}

/// 自测用：确认 L1 落盘装配可用（不写任何业务数据）。
#[tauri::command]
pub fn library_ready(state: State<'_, AppState>) -> CommandOutcome {
    CommandOutcome::ok(
        "library_ready",
        format!("音乐库已装配：{}", state.library.path().to_string_lossy()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::library::PlayerState;

    #[test]
    fn snapshot_exposes_three_standard_surfaces() {
        let mut p = PlayerState::default();
        let t = TrackRef { id: "netease:1".into(), title: "晴天".into(), duration: 200.0, ..TrackRef::default() };
        p.set_queue(vec![t], None);
        p.seek(1_000_000);
        let s = PlayerSnapshot::of(&p);
        assert_eq!(s.playback_state, "playing");
        assert_eq!(s.queue_length, 1);
        assert!(s.metadata.contains_key("mpris:trackid"));
        assert!(s.media_metadata.contains_key("title"));
        assert_eq!(s.position_state.expect("state").get("position").and_then(|v| v.as_f64()), Some(1.0));
    }

    #[test]
    fn resolved_dto_fields_match_l2_contract() {
        let d = ResolvedLinkDto {
            url: "https://x/a.mp3".into(),
            ext: "mp3".into(),
            bitrate: 128,
            level: "standard".into(),
            expires_at: String::new(),
        };
        let v = serde_json::to_value(&d).expect("ser");
        assert_eq!(v["expiresAt"], "");
        assert_eq!(v["bitrate"], 128);
        assert!(v.get("expires_at").is_none());
    }
}

/// 读取本地回环流代理的装配态：WebView `<audio>` 用它把音源直链换成本地代理 URL。
/// 只查全局 OnceLock，不启动线程、不取链；未装配时返回 ok=false。
#[tauri::command]
pub fn stream_proxy() -> StreamProxyDto {
    match crate::l1::stream_proxy::get() {
        Some(p) => StreamProxyDto { ok: true, base: p.base(), token: p.token.clone(), port: p.port },
        None => StreamProxyDto { ok: false, base: String::new(), token: String::new(), port: 0 },
    }
}
