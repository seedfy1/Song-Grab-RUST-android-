//! L1 音乐库落盘适配：单一《音乐库.json》+ 临时文件原子改名。
//!
//! 沿用 L1 `store.rs` 的落盘惯例（tmp + rename，失败清理临时文件）。
//! Tauri 官方建议的数据目录为 `appLocalDataDir()`（${localDataDir}/${identifier}，
//! 除非 `app > appDirectoriesOverride` 覆盖），见 Tauri v2 path API 文档；
//! 本实现默认取 `l0::config::app_root()`（与既有 cookies.txt / netease_cookie.txt /
//! source_cookies.json 同目录），由 L6 装配时可传入其它目录，不硬编码用户路径。
//! 跨平台用户目录行为、多实例并发写入：信息不足，未验证。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::l0::error::{AppError, ErrorCode};
use crate::l0::library::{Favorite, FavoriteFolder, LibraryBook, Playlist, TrackRef};

pub const LIBRARY_FILE: &str = "音乐库.json";

/// 音乐库落盘端口：内部持锁，命令层经 `tauri::State` 取用。
pub struct LibraryStore {
    path: PathBuf,
    book: Mutex<LibraryBook>,
}

fn read_book(path: &Path) -> Result<LibraryBook, AppError> {
    if !path.is_file() {
        return Ok(LibraryBook::default());
    }
    let text = std::fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Ok(LibraryBook::default());
    }
    Ok(serde_json::from_str::<LibraryBook>(&text)?)
}

fn write_book_atomic(path: &Path, book: &LibraryBook) -> Result<(), AppError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(book)?;
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    std::fs::write(&tmp, text.as_bytes())?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

/// RFC3339 风格的当前时间戳（秒精度，UTC）。不引入 chrono / time crate：
/// 用 Unix 纪元秒换算民用日期，仅用于收藏/歌单时间标记，不是高精度时钟。
pub fn now_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant 的 civil_from_days（公历，days 自 1970-01-01）。
/// 纯算术，避免新增时间库；对 1970 年后的日期有效。
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y += if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

fn guard<'a>(slot: &'a Mutex<LibraryBook>) -> std::sync::MutexGuard<'a, LibraryBook> {
    slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl LibraryStore {
    /// 以某个目录装配；目录下读写《音乐库.json》。
    pub fn in_dir(dir: &Path) -> Result<Self, AppError> {
        let path = dir.join(LIBRARY_FILE);
        let mut book = read_book(&path)?;
        let stamp = now_stamp();
        // 整套重做：旧展平收藏迁入默认夹，保证任何时刻至少有一个默认夹。
        let changed = book.ensure_default_folder(&stamp);
        if changed {
            write_book_atomic(&path, &book)?;
        }
        Ok(Self {
            path,
            book: Mutex::new(book),
        })
    }

    /// 默认装配：应用根目录（既有配置文件同目录）。
    pub fn at_app_root() -> Result<Self, AppError> {
        Self::in_dir(&crate::l0::config::app_root()?)
    }

    /// 装配失败时的兜底：内存空库 + 默认路径，不做任何写入。
    /// 后续命令的 persist 仍会返回真实 IO 错误，不把"装配失败"包装成成功。
    pub fn empty_for_fallback() -> Self {
        let path = crate::l0::config::app_root()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(LIBRARY_FILE);
        Self {
            path,
            book: Mutex::new(LibraryBook::default()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn persist(&self, book: &LibraryBook) -> Result<(), AppError> {
        write_book_atomic(&self.path, book)
    }

    // ------------------------------------------------------------ 收藏夹（多夹、曲目可跨夹）

    pub fn folders(&self) -> Vec<FavoriteFolder> {
        guard(&self.book).folders.values().cloned().collect()
    }

    pub fn folder(&self, id: &str) -> Option<FavoriteFolder> {
        guard(&self.book).folders.get(id).cloned()
    }

    /// 展平收藏视图（兼容 favorite_list）：同曲在多个夹只出现一次。
    pub fn favorites(&self) -> Vec<Favorite> {
        guard(&self.book).all_favorites()
    }

    pub fn has_favorite(&self, id: &str) -> bool {
        guard(&self.book).has_favorite_in_any_folder(id)
    }

    pub fn folder_ids_of(&self, track_id: &str) -> Vec<String> {
        guard(&self.book).folder_ids_of(track_id)
    }

    /// 单击收藏：只进默认夹（默认夹由装配时保证存在）。
    pub fn add_favorite(&self, track: TrackRef) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let fid = b.default_folder_id();
        let added = b.star_into(&fid, track, &now_stamp());
        self.persist(&b)?;
        Ok(added)
    }

    /// 点红色心形 = 取消收藏：从所有收藏夹移出，回到空心。
    pub fn remove_favorite(&self, id: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let removed = b.unstar_everywhere(id, &now_stamp());
        if removed { self.persist(&b)?; }
        Ok(removed)
    }

    pub fn add_favorite_to(&self, folder_id: &str, track: TrackRef) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let added = b.star_into(folder_id, track, &now_stamp());
        if added { self.persist(&b)?; }
        Ok(added)
    }

    pub fn remove_favorite_from(&self, folder_id: &str, track_id: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let removed = b.unstar_from(folder_id, track_id, &now_stamp());
        if removed { self.persist(&b)?; }
        Ok(removed)
    }

    pub fn create_folder(&self, name: &str, cover: &str) -> Result<Option<FavoriteFolder>, AppError> {
        let mut b = guard(&self.book);
        let stamp = now_stamp();
        let id = format!("folder-{}", std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0));
        let made = b.create_folder(&id, name, cover, &stamp);
        if made.is_some() { self.persist(&b)?; }
        Ok(made)
    }

    pub fn rename_folder(&self, id: &str, name: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.rename_folder(id, name, &now_stamp());
        if ok { self.persist(&b)?; }
        Ok(ok)
    }

    pub fn set_folder_cover(&self, id: &str, cover: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.set_folder_cover(id, cover, &now_stamp());
        if ok { self.persist(&b)?; }
        Ok(ok)
    }

    /// 默认夹不可删，保证「单击进默认夹」永远有落点。
    pub fn delete_folder(&self, id: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.delete_folder(id);
        if ok { self.persist(&b)?; }
        Ok(ok)
    }

    // ------------------------------------------------------------ 歌单

    pub fn playlists(&self) -> Vec<Playlist> {
        guard(&self.book).playlists.values().cloned().collect()
    }

    pub fn playlist(&self, id: &str) -> Option<Playlist> {
        guard(&self.book).playlists.get(id).cloned()
    }

    /// 单次持锁建单（含可选初始曲目）；create_playlist 与导入建单共用，
    /// 避免同一 Mutex 上先后两次 guard 依赖 RAII 时序。
    fn create_inner(&self, name: &str, cover: &str, tracks: Vec<TrackRef>) -> Result<Option<Playlist>, AppError> {
        let mut b = guard(&self.book);
        let stamp = now_stamp();
        // 用纳秒时间戳做稳定 id，不引入 uuid crate；同纳秒并发冲突时 create_playlist 返回 None。
        let id = format!("pl-{}", std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0));
        let made = b.create_playlist(&id, name, &stamp);
        if made.is_none() {
            return Ok(None);
        }
        for t in tracks {
            b.add_track(&id, t, &stamp);
        }
        if !cover.is_empty() {
            b.set_playlist_cover(&id, cover, &stamp);
        }
        let out = b.playlists.get(&id).cloned();
        self.persist(&b)?;
        Ok(out)
    }

    /// 用稳定 id 创建；调用方给 id（本实现用时间戳，不引入 uuid crate）。
    pub fn create_playlist(&self, name: &str) -> Result<Option<Playlist>, AppError> {
        self.create_inner(name, "", Vec::new())
    }

    /// 整套重做后的建单入口：名称 + 封面（曲目封面或用户上传压缩图）。
    pub fn create_playlist_with_cover(&self, name: &str, cover: &str) -> Result<Option<Playlist>, AppError> {
        self.create_inner(name, cover, Vec::new())
    }

    pub fn set_playlist_cover(&self, id: &str, cover: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.set_playlist_cover(id, cover, &now_stamp());
        if ok { self.persist(&b)?; }
        Ok(ok)
    }

    /// 导入建单：直接放入给定曲目序列（XSPF / M3U8 解析结果）。
    pub fn create_playlist_with_tracks(
        &self,
        name: &str,
        tracks: Vec<TrackRef>,
    ) -> Result<Option<Playlist>, AppError> {
        self.create_inner(name, "", tracks)
    }

    pub fn rename_playlist(&self, id: &str, name: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.rename_playlist(id, name, &now_stamp());
        if ok {
            self.persist(&b)?;
        }
        Ok(ok)
    }

    pub fn delete_playlist(&self, id: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.delete_playlist(id);
        if ok {
            self.persist(&b)?;
        }
        Ok(ok)
    }

    pub fn add_track(&self, id: &str, track: TrackRef) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.add_track(id, track, &now_stamp());
        if ok {
            self.persist(&b)?;
        }
        Ok(ok)
    }

    pub fn remove_track(&self, id: &str, track_id: &str) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.remove_track(id, track_id, &now_stamp());
        if ok {
            self.persist(&b)?;
        }
        Ok(ok)
    }

    pub fn reorder_tracks(&self, id: &str, order: &[String]) -> Result<bool, AppError> {
        let mut b = guard(&self.book);
        let ok = b.reorder_tracks(id, order, &now_stamp());
        if ok {
            self.persist(&b)?;
        }
        Ok(ok)
    }

    pub fn stats(&self) -> (usize, usize, usize, usize) {
        let b = guard(&self.book);
        let tracks: usize = b.playlists.values().map(|p| p.tracks.len()).sum();
        let favorites: usize = b.all_favorites().len();
        (favorites, b.folders.len(), b.playlists.len(), tracks)
    }
}

/// 校验导入文本规模，避免超大字符串直接进解析（沿用 L5 的限长风格）。
pub fn check_import_text(text: &str) -> Result<(), AppError> {
    if text.len() > 2_000_000 {
        return Err(AppError::new(ErrorCode::Other, "播放列表文本过大（上限 2MB）"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l0::library::DEFAULT_FOLDER_ID;

    #[test]
    fn civil_from_days_epoch() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(1), (1970, 1, 2));
    }

    #[test]
    fn stamp_shape_is_rfc3339_like() {
        let s = now_stamp();
        assert_eq!(s.len(), 20);
        assert!(s.ends_with('Z'));
        assert_eq!(s.as_bytes()[4], b'-');
        assert_eq!(s.as_bytes()[10], b'T');
    }

    #[test]
    fn empty_text_passes_and_oversize_rejected() {
        assert!(check_import_text("").is_ok());
        assert!(check_import_text(&"x".repeat(2_000_001)).is_err());
    }

    #[test]
    fn store_roundtrip_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("sg_library_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        {
            let s = LibraryStore::in_dir(&dir).expect("open");
            let t = TrackRef { id: "netease:1".into(), title: "晴天".into(), ..Default::default() };
            assert!(s.add_favorite(t.clone()).expect("star"));
            let p = s.create_playlist("通勤").expect("create").expect("playlist");
            assert!(s.add_track(&p.id, t).expect("add"));
        }
        {
            let s = LibraryStore::in_dir(&dir).expect("reopen");
            assert_eq!(s.favorites().len(), 1);
            assert_eq!(s.playlists().len(), 1);
            assert_eq!(s.stats(), (1, 1, 1, 1));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_are_independent_and_track_may_be_in_many() {
        let dir = std::env::temp_dir().join(format!("sg_folders_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let s = LibraryStore::in_dir(&dir).expect("open");
        assert_eq!(s.folders().len(), 1);
        assert!(s.folders()[0].is_default);
        let t = TrackRef { id: "qq:9".into(), title: "晴天".into(), ..Default::default() };
        assert!(s.add_favorite(t.clone()).expect("default add"));
        let f = s.create_folder("深夜", "data:image/png;base64,AA").expect("create").expect("folder");
        assert_eq!(f.cover, "data:image/png;base64,AA");
        assert!(s.add_favorite_to(&f.id, t.clone()).expect("add to folder"));
        assert_eq!(s.folder_ids_of("qq:9").len(), 2);
        assert_eq!(s.favorites().len(), 1, "展平视图去重");
        assert!(!s.delete_folder(DEFAULT_FOLDER_ID).expect("delete default"));
        // 红心单击取消：从所有夹消失，歌单不受影响。
        let p = s.create_playlist_with_cover("通勤", "data:image/png;base64,BB").expect("pl").expect("playlist");
        assert_eq!(p.cover, "data:image/png;base64,BB");
        assert!(s.add_track(&p.id, t.clone()).expect("pl add"));
        assert!(s.remove_favorite("qq:9").expect("unstar"));
        assert!(!s.has_favorite("qq:9"));
        assert_eq!(s.folder_ids_of("qq:9").len(), 0);
        assert_eq!(s.playlist(&p.id).expect("pl").tracks.len(), 1, "歌单与收藏独立");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
