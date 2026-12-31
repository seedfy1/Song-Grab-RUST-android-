//! FileStore：Store 端口的生产实现——单一《歌曲元数据记录.json》+ 旧版每曲同名 `.json` 惰性对账。
//! 只做映射与落盘，不 spawn 外部进程；错误统一走 L0 AppError。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::l0::dto::SongDto;
use crate::l0::error::{AppError, ErrorCode};
use crate::l2::traits::Store;

/// 保存目录里的单一歌曲元数据记录文件名。
pub const METADATA_RECORD_FILE: &str = "歌曲元数据记录.json";

const LEGACY_AUDIO_EXTS: [&str; 5] = ["m4a", "mp3", "flac", "wav", "mp4"];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RecordBook {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    records: BTreeMap<String, SongDto>,
}

fn default_version() -> u32 {
    1
}

impl Default for RecordBook {
    fn default() -> Self {
        Self {
            version: 1,
            records: BTreeMap::new(),
        }
    }
}

/// 文件落库实现：通用 save 保留；生产下载走 save_record 写单一记录文件。
pub struct FileStore;

fn record_path(audio_path: &Path) -> PathBuf {
    let dir = audio_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    dir.join(METADATA_RECORD_FILE)
}

fn read_book(path: &Path) -> Result<RecordBook, AppError> {
    if !path.is_file() {
        return Ok(RecordBook::default());
    }
    let text = std::fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Ok(RecordBook::default());
    }
    let mut book: RecordBook = serde_json::from_str(&text)?;
    if book.version == 0 {
        book.version = 1;
    }
    Ok(book)
}

/// 临时文件 + 原子改名写记录文件；失败清理临时文件，不破坏原有记录。
fn write_book_atomic(path: &Path, book: &RecordBook) -> Result<(), AppError> {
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

fn audio_key(audio_path: &Path) -> Result<String, AppError> {
    audio_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| AppError::new(ErrorCode::Io, "音频文件名为空，无法写入记录"))
}

impl Store for FileStore {
    fn save(&self, song: &SongDto, dest: &Path) -> Result<(), AppError> {
        if dest.as_os_str().is_empty() {
            return Err(AppError::new(ErrorCode::Io, "落库目标路径为空"));
        }
        let text = serde_json::to_string_pretty(song)?;
        std::fs::write(dest, text)?;
        Ok(())
    }

    fn save_record(&self, song: &SongDto, audio_path: &Path) -> Result<(), AppError> {
        if audio_path.as_os_str().is_empty() {
            return Err(AppError::new(ErrorCode::Io, "落库目标路径为空"));
        }
        let path = record_path(audio_path);
        let key = audio_key(audio_path)?;
        let mut book = read_book(&path)?;
        book.version = 1;
        book.records.insert(key, song.clone());
        write_book_atomic(&path, &book)
    }

    fn reconcile_records(&self, dir: &Path) -> Result<(usize, usize), AppError> {
        if dir.as_os_str().is_empty() || !dir.is_dir() {
            return Ok((0, 0));
        }
        let path = dir.join(METADATA_RECORD_FILE);
        let mut book = read_book(&path)?;
        let mut legacy: Vec<(PathBuf, String, SongDto)> = Vec::new();
        let entries = std::fs::read_dir(dir)?;
        let mut dir_entries: Vec<PathBuf> = Vec::new();
        for entry in entries {
            dir_entries.push(entry?.path());
        }
        dir_entries.sort();
        for candidate in dir_entries {
            if !candidate.is_file() {
                continue;
            }
            let Some(name) = candidate.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.to_ascii_lowercase().ends_with(".json") || name == METADATA_RECORD_FILE {
                continue;
            }
            let Some(stem) = candidate.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(audio) = LEGACY_AUDIO_EXTS
                .iter()
                .map(|ext| dir.join(format!("{stem}.{ext}")))
                .find(|p| p.is_file())
            else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&candidate) else {
                continue;
            };
            let Ok(song) = serde_json::from_str::<SongDto>(&text) else {
                continue;
            };
            let Ok(key) = audio_key(&audio) else {
                continue;
            };
            legacy.push((candidate, key, song));
        }
        if legacy.is_empty() {
            return Ok((0, 0));
        }
        let mut merged = 0usize;
        for (_, key, song) in &legacy {
            if book.records.contains_key(key) {
                continue;
            }
            book.records.insert(key.clone(), song.clone());
            merged += 1;
        }
        if merged > 0 {
            book.version = 1;
            write_book_atomic(&path, &book)?;
        }
        let mut removed = 0usize;
        for (legacy_path, _, _) in &legacy {
            if std::fs::remove_file(legacy_path).is_ok() {
                removed += 1;
            }
        }
        Ok((merged, removed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str, artist: &str) -> SongDto {
        SongDto {
            id: "1".to_owned(),
            name: name.to_owned(),
            artist: artist.to_owned(),
            album: String::new(),
            duration: 215.5,
            size: 0,
            bitrate: 0,
            cover: String::new(),
            link: String::new(),
            extra: serde_json::Map::new(),
            source: None,
            ..Default::default()
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sg_store_{}_{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn empty_dest_is_registered_not_faked() {
        let err = FileStore.save(&song("星河万里", "ROM邢锐"), Path::new("")).expect_err("empty path");
        assert_eq!(err.code(), ErrorCode::Io);
    }

    #[test]
    fn save_record_merges_one_file_and_overwrites_same_key() {
        let dir = temp_dir("merge");
        let audio_a = dir.join("a.m4a");
        let audio_b = dir.join("b.mp3");
        FileStore.save_record(&song("甲", "作者甲"), &audio_a).expect("a");
        FileStore.save_record(&song("乙", "作者乙"), &audio_b).expect("b");
        FileStore.save_record(&song("甲改", "作者甲"), &audio_a).expect("a2");
        assert!(!dir.join("a.json").exists(), "不得再生成每曲同名 json");
        assert!(!dir.join("b.json").exists());
        let path = dir.join(METADATA_RECORD_FILE);
        assert!(path.is_file());
        let book: RecordBook = serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("parse");
        assert_eq!(book.records.len(), 2, "重复下载同一键只覆盖不追加");
        assert_eq!(book.records.get("a.m4a").map(|s| s.name.as_str()), Some("甲改"));
        assert_eq!(book.records.get("b.mp3").map(|s| s.name.as_str()), Some("乙"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconcile_merges_legacy_sidecars_and_deletes_them() {
        let dir = temp_dir("reconcile");
        std::fs::write(dir.join("旧歌.m4a"), b"audio").expect("audio");
        std::fs::write(
            dir.join("旧歌.json"),
            serde_json::to_string_pretty(&song("旧歌", "旧作者")).expect("json"),
        )
        .expect("legacy");
        std::fs::write(dir.join("无效.json"), b"not json").expect("invalid");
        std::fs::write(dir.join("无音频.json"), serde_json::to_string(&song("无音频", "x")).expect("json")).expect("orphan");
        let (merged, removed) = FileStore.reconcile_records(&dir).expect("reconcile");
        assert_eq!((merged, removed), (1, 1));
        assert!(!dir.join("旧歌.json").exists(), "已合并的旧旁路应清理");
        assert!(dir.join("无效.json").exists(), "无法解析的旧文件保留");
        assert!(dir.join("无音频.json").exists(), "无对应音频的旧文件保留");
        let book: RecordBook = serde_json::from_str(
            &std::fs::read_to_string(dir.join(METADATA_RECORD_FILE)).expect("read"),
        )
        .expect("parse");
        assert_eq!(book.records.get("旧歌.m4a").map(|s| s.name.as_str()), Some("旧歌"));
        let (merged2, removed2) = FileStore.reconcile_records(&dir).expect("idempotent");
        assert_eq!((merged2, removed2), (0, 0), "对账幂等");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
