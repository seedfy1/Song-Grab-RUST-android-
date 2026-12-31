//! LocalLibraryAdapter：本地音频目录扫描、标签读取与标签写回。
//!
//! 社区依据：lofty（纯 Rust 音频元数据）官方文档的 `read_from_path` /
//! `TaggedFileExt::primary_tag` / `Accessor` 口径；扫描只走显式传参目录，
//! 不做全盘枚举，深度与数量有硬上限（避免无界 IO）。
//! 本文件不发网络、不碰窗口、不注册命令；由 L5 薄封装调用。

use std::path::{Path, PathBuf};

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use serde::Serialize;

use crate::l0::error::{AppError, ErrorCode};
use crate::l1::lofty_adapter::{LoftyAdapter, TagWriteInput};
use crate::l2::traits::MetadataReader;

/// 扫描硬上限：单次最多 2000 个文件、递归 6 层，防止误选盘符后长时间阻塞命令线程。
pub const MAX_FILES: usize = 2000;
pub const MAX_DEPTH: usize = 6;
const AUDIO_EXTS: [&str; 8] = ["mp3", "flac", "m4a", "mp4", "ogg", "wav", "aac", "opus"];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTrackDto {
    pub id: String,
    pub path: String,
    pub file_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub bitrate: u32,
    pub sample_rate: u32,
    pub channels: u8,
    pub format: String,
    pub has_lyrics: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LocalLibraryAdapter;

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn mask(err: impl std::fmt::Display) -> AppError {
    AppError::new(
        ErrorCode::Io,
        format!("本地音频读取失败：{}", crate::l0::mask::mask_log(&err.to_string())),
    )
}

/// 递归收集候选路径；只跟普通目录，不跟随符号链接目录（避免环与越界）。
fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || out.len() >= MAX_FILES {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(v) => v,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_FILES {
            return;
        }
        let p = entry.path();
        let ty = match entry.file_type() {
            Ok(v) => v,
            Err(_) => continue,
        };
        if ty.is_dir() && !ty.is_symlink() {
            walk(&p, depth + 1, out);
        } else if ty.is_file() && is_audio(&p) {
            out.push(p);
        }
    }
}

impl LocalLibraryAdapter {
    /// 扫描显式目录。返回按文件名排序的曲目列表；单文件解析失败跳过而非整批失败。
    pub fn scan(&self, dir: &Path) -> Result<Vec<LocalTrackDto>, AppError> {
        if !dir.is_dir() {
            return Err(AppError::new(ErrorCode::NotFound, "目录不存在或不是文件夹"));
        }
        let mut paths = Vec::new();
        walk(dir, 0, &mut paths);
        paths.sort();
        let reader = LoftyAdapter;
        let mut out = Vec::new();
        for p in paths {
            if out.len() >= MAX_FILES {
                break;
            }
            if let Some(dto) = self.read_one(&p, &reader) {
                out.push(dto);
            }
        }
        Ok(out)
    }

    fn read_one(&self, path: &Path, reader: &LoftyAdapter) -> Option<LocalTrackDto> {
        let tagged = lofty::read_from_path(path).ok()?;
        let props = tagged.properties();
        let tag = tagged.primary_tag();
        // lofty 0.26 `tag::Accessor::{title,artist,album}` 返回 Option<Cow<'_, str>>，
        // 旧写法 unwrap_or("") 传入 &str 与 Cow<str> 不匹配（E0308）。
        // docs.rs/lofty/tag/trait.Accessor.html：Option<Cow<'_, str>> 的提供方法。
        let (title, artist, album) = tag
            .map(|t| (
                t.title().map(|v| v.into_owned()).unwrap_or_default(),
                t.artist().map(|v| v.into_owned()).unwrap_or_default(),
                t.album().map(|v| v.into_owned()).unwrap_or_default(),
            ))
            .unwrap_or_default();
        let has_lyrics = tag
            .and_then(|t| t.get_string(lofty::tag::ItemKey::UnsyncLyrics)
                .or_else(|| t.get_string(lofty::tag::ItemKey::Lyrics)))
            .is_some();
        let _ = reader.read(path).ok(); // 只确认可读，字段以 lofty 原生属性为准
        let file_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Some(LocalTrackDto {
            id: format!("local:{}", path.display()),
            path: path.to_string_lossy().into_owned(),
            file_name: file_name.clone(),
            title: if title.is_empty() { file_name } else { title },
            artist,
            album,
            duration: props.duration().as_secs_f64(),
            bitrate: props.audio_bitrate().unwrap_or(0),
            sample_rate: props.sample_rate().unwrap_or(0),
            channels: props.channels().unwrap_or(0),
            // FileProperties 无 file_type()；file_type() 属 lofty::file::TaggedFileExt，
            // docs.rs/lofty/file/trait.TaggedFileExt.html 明确返回 FileType。
            format: format!("{:?}", tagged.file_type()),
            has_lyrics,
        })
    }

    /// 写回标题/作者/专辑；不覆盖内嵌歌词与封面（传 None 保留）。
    pub fn write_tags(&self, path: &Path, title: &str, artist: &str, album: &str) -> Result<(), AppError> {
        let current = self.scan_one(path)?;
        LoftyAdapter.write_tags_with(
            path,
            &TagWriteInput {
                title: title.to_owned(),
                artist: artist.to_owned(),
                album: album.to_owned(),
                lyrics: None,
                cover: None,
            },
        )?;
        // 写完回读确认，避免"写成功但落盘内容不符"被包装成成功。
        let after = self.scan_one(path)?;
        // lofty 写回可能对首尾空白做规范化，按 trim 后比较避免误报"校验不一致"。
        if after.title.trim() != title.trim() || after.artist.trim() != artist.trim()
            || after.album.trim() != album.trim() {
            return Err(AppError::new(ErrorCode::Other, "标签写回后校验不一致"));
        }
        let _ = current;
        Ok(())
    }

    fn scan_one(&self, path: &Path) -> Result<LocalTrackDto, AppError> {
        if !path.is_file() {
            return Err(AppError::new(ErrorCode::NotFound, "音频文件不存在"));
        }
        self.read_one(path, &LoftyAdapter).ok_or_else(|| mask("无法解析该文件"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_exts_are_recognized_case_insensitively() {
        assert!(is_audio(Path::new("a.MP3")));
        assert!(is_audio(Path::new("a.flac")));
        assert!(!is_audio(Path::new("a.txt")));
        assert!(!is_audio(Path::new("a")));
    }

    #[test]
    fn scan_rejects_missing_dir() {
        let r = LocalLibraryAdapter.scan(Path::new("__no_such_dir_for_local_scan__"));
        assert!(r.is_err());
    }

    #[test]
    fn limits_are_bounded() {
        // clippy::assertions_on_constants 官方推荐：把编译期常量断言移入 const 块
        // （clippy issue #12847 修复后 const 断言不再触发该 lint）；与 stream_proxy.rs
        // 既有 6 处 `const { assert!(..) };` 保持同一口径。
        const { assert!(MAX_FILES > 0 && MAX_FILES <= 5000); };
        const { assert!(MAX_DEPTH > 0 && MAX_DEPTH <= 10); };
    }
}
