//! LoftyAdapter：纯 Rust 读属性（时长/码率/采样率/声道/格式）与写标签。
//!
//! 写入口径：歌名、作者、专辑名、内嵌歌词、内嵌封面；不写专辑作者。
//! 封面只网易侧写，B站侧挂起（来源未定）；写完回读确认。

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::{Accessor, ItemKey, Tag, TagType};
use lofty::tag::TagExt;

use crate::l0::dto::{QualityDto, SongDto};
use crate::l0::error::{AppError, ErrorCode};
use crate::l0::mask::mask_log;
use crate::l2::dto::MetadataDto;
use crate::l2::traits::MetadataReader;

#[derive(Debug, Clone, Default)]
pub struct LoftyAdapter;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagWriteInput {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub lyrics: Option<String>,
    pub cover: Option<Vec<u8>>,
}

fn map_lofty_err(context: &str, err: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Other, format!("{context}：{}", mask_log(&err.to_string())))
}

fn detect_mime(bytes: &[u8]) -> MimeType {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        MimeType::Png
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        MimeType::Jpeg
    } else if bytes.starts_with(b"GIF8") {
        MimeType::Gif
    } else if bytes.starts_with(b"BM") {
        MimeType::Bmp
    } else {
        MimeType::Unknown("application/octet-stream".to_owned())
    }
}

impl LoftyAdapter {
    fn read_lyrics(tag: &Tag) -> Option<String> {
        tag.get_string(ItemKey::UnsyncLyrics)
            .or_else(|| tag.get_string(ItemKey::Lyrics))
            .map(str::to_owned)
    }

    /// 写标签并按输入落盘；内部不联网，便于单测。
    pub fn write_tags_with(&self, path: &Path, input: &TagWriteInput) -> Result<(), AppError> {
        let tagged = lofty::read_from_path(path)
            .map_err(|e| map_lofty_err("读取音频失败", e))?;
        let tag_type = tagged.primary_tag_type();
        let mut tag = match tagged.primary_tag() {
            Some(existing) => existing.clone(),
            None => Tag::new(tag_type),
        };
        tag.set_title(input.title.clone());
        tag.set_artist(input.artist.clone());
        tag.set_album(input.album.clone());
        if let Some(lyrics) = input.lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
            let primary_key = if tag.tag_type() == TagType::Id3v2 {
                ItemKey::UnsyncLyrics
            } else {
                ItemKey::Lyrics
            };
            let mut inserted = tag.insert_text(primary_key, lyrics.to_owned());
            if !inserted {
                let alt = if primary_key == ItemKey::Lyrics {
                    ItemKey::UnsyncLyrics
                } else {
                    ItemKey::Lyrics
                };
                inserted = tag.insert_text(alt, lyrics.to_owned());
            }
            if !inserted {
                return Err(AppError::new(
                    ErrorCode::Other,
                    "歌词键不被当前标签格式支持",
                ));
            }
        }
        if let Some(cover) = input.cover.as_deref().filter(|b| !b.is_empty()) {
            let picture = Picture::unchecked(cover.to_vec())
                .pic_type(PictureType::CoverFront)
                .mime_type(detect_mime(cover))
                .description("Cover")
                .build();
            tag.remove_picture_type(PictureType::CoverFront);
            tag.push_picture(picture);
        }
        tag.save_to_path(path, WriteOptions::default())
            .map_err(|e| map_lofty_err("写入音频标签失败", e))?;
        self.verify_written(path, input)
    }

    /// 写完回读确认：歌名/作者/专辑名/歌词/封面逐项核对。
    fn verify_written(&self, path: &Path, input: &TagWriteInput) -> Result<(), AppError> {
        let tagged = lofty::read_from_path(path)
            .map_err(|e| map_lofty_err("回读音频失败", e))?;
        let tag = tagged
            .primary_tag()
            .or_else(|| tagged.first_tag())
            .ok_or_else(|| AppError::new(ErrorCode::Other, "写入后回读未找到标签"))?;
        let title = tag.title().map(|v| v.to_string()).unwrap_or_default();
        let artist = tag.artist().map(|v| v.to_string()).unwrap_or_default();
        let album = tag.album().map(|v| v.to_string()).unwrap_or_default();
        if title != input.title || artist != input.artist || album != input.album {
            return Err(AppError::new(ErrorCode::Other, "标签回读与写入不一致"));
        }
        if let Some(lyrics) = input.lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
            let got = Self::read_lyrics(tag).unwrap_or_default();
            if got != lyrics {
                return Err(AppError::new(ErrorCode::Other, "歌词回读与写入不一致"));
            }
        }
        if let Some(cover) = input.cover.as_deref().filter(|b| !b.is_empty()) {
            let ok = tag
                .pictures()
                .iter()
                .any(|p| p.pic_type() == PictureType::CoverFront && p.data() == cover);
            if !ok {
                return Err(AppError::new(ErrorCode::Other, "封面回读与写入不一致"));
            }
        }
        Ok(())
    }

    fn fetch_cover(url: &str) -> Result<Vec<u8>, AppError> {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "封面地址为空"));
        }
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .timeout(Duration::from_secs(60))
            .build();
        let resp = agent
            .get(trimmed)
            .call()
            .map_err(|e| map_lofty_err("下载封面失败", e))?;
        let status = resp.status();
        if !(200..300).contains(&status) {
            return Err(AppError::new(
                ErrorCode::Other,
                format!("下载封面失败：HTTP {status}"),
            ));
        }
        let mut bytes = Vec::new();
        resp.into_reader()
            .read_to_end(&mut bytes)
            .map_err(|e| map_lofty_err("读取封面失败", e))?;
        if bytes.is_empty() {
            return Err(AppError::new(ErrorCode::Other, "下载封面为空"));
        }
        Ok(bytes)
    }
}

fn is_netease_song(song: &SongDto) -> bool {
    let platform = song
        .source
        .as_ref()
        .map(|s| s.platform.as_str())
        .unwrap_or("");
    platform.eq_ignore_ascii_case("netease")
        || (!song.id.is_empty() && song.id.bytes().all(|b| b.is_ascii_digit()))
}

impl MetadataReader for LoftyAdapter {
    fn read(&self, path: &Path) -> Result<MetadataDto, AppError> {
        let tagged = lofty::read_from_path(path)
            .map_err(|e| map_lofty_err("读取音频属性失败", e))?;
        let props = tagged.properties();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let format = if ext.is_empty() {
            format!("{:?}", tagged.file_type()).to_ascii_lowercase()
        } else {
            ext
        };
        let bitrate = props
            .audio_bitrate()
            .or_else(|| props.overall_bitrate())
            .map(|kbps| kbps.saturating_mul(1000));
        let mut tags = BTreeMap::new();
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(title) = tag.title() {
                tags.insert("title".to_owned(), title.to_string());
            }
            if let Some(artist) = tag.artist() {
                tags.insert("artist".to_owned(), artist.to_string());
            }
            if let Some(album) = tag.album() {
                tags.insert("album".to_owned(), album.to_string());
            }
            if let Some(lyrics) = Self::read_lyrics(tag) {
                tags.insert("lyrics".to_owned(), lyrics);
            }
            if let Some(pic) = tag.pictures().first() {
                let mime = pic
                    .mime_type()
                    .map(|m| m.as_str().to_owned())
                    .unwrap_or_else(|| "image/*".to_owned());
                tags.insert("APIC".to_owned(), mime);
            }
        }
        Ok(MetadataDto {
            duration: props.duration().as_secs_f64(),
            quality: QualityDto {
                format,
                bitrate,
                sample_rate: props.sample_rate(),
                channels: props.channels(),
            },
            tags,
        })
    }

    fn write_tags(&self, song: &SongDto, path: &Path, lyrics: Option<&str>) -> Result<(), AppError> {
        let cover = if is_netease_song(song) && !song.cover.trim().is_empty() {
            Some(Self::fetch_cover(&song.cover)?)
        } else {
            None
        };
        let input = TagWriteInput {
            title: song.name.clone(),
            artist: song.artist.clone(),
            album: song.album.clone(),
            lyrics: lyrics.map(str::to_owned),
            cover,
        };
        self.write_tags_with(path, &input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sg_lofty_{}_{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn minimal_mp3(path: &Path) {
        let mut bytes = Vec::new();
        for _ in 0..8 {
            bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            bytes.extend(std::iter::repeat_n(0u8, 413));
        }
        std::fs::write(path, bytes).expect("write mp3");
    }

    #[test]
    fn tag_write_read_roundtrip_with_lyrics_and_cover() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("song.mp3");
        minimal_mp3(&path);
        let cover = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        let input = TagWriteInput {
            title: "晴天".to_owned(),
            artist: "周杰伦".to_owned(),
            album: "叶惠美".to_owned(),
            lyrics: Some("[00:00.00]晴天".to_owned()),
            cover: Some(cover.clone()),
        };
        let adapter = LoftyAdapter;
        adapter.write_tags_with(&path, &input).expect("write");
        let meta = adapter.read(&path).expect("read");
        assert_eq!(meta.tags.get("title").map(String::as_str), Some("晴天"));
        assert_eq!(meta.tags.get("artist").map(String::as_str), Some("周杰伦"));
        assert_eq!(meta.tags.get("album").map(String::as_str), Some("叶惠美"));
        assert_eq!(meta.tags.get("lyrics").map(String::as_str), Some("[00:00.00]晴天"));
        assert!(meta.tags.contains_key("APIC"));
        let tagged = lofty::read_from_path(&path).expect("reopen");
        let tag = tagged.primary_tag().expect("tag");
        let pic = tag.pictures().first().expect("cover");
        assert_eq!(pic.data(), cover.as_slice());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_properties_from_minimal_mp3() {
        let dir = temp_dir("props");
        let path = dir.join("song.mp3");
        minimal_mp3(&path);
        let meta = LoftyAdapter.read(&path).expect("read");
        assert_eq!(meta.quality.format, "mp3");
        assert_eq!(meta.quality.sample_rate, Some(44100));
        assert_eq!(meta.quality.channels, Some(2));
        assert_eq!(meta.quality.bitrate, Some(128000));
        assert!(meta.duration > 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_tags_for_bili_skips_cover_source() {
        let dir = temp_dir("bili_cover");
        let path = dir.join("song.mp3");
        minimal_mp3(&path);
        let song = SongDto {
            id: "BV1xx411c7mD".to_owned(),
            name: "晴天".to_owned(),
            artist: "周杰伦".to_owned(),
            album: "叶惠美".to_owned(),
            cover: "https://pic.example/x.jpg".to_owned(),
            ..Default::default()
        };
        let adapter = LoftyAdapter;
        adapter.write_tags(&song, &path, None).expect("write");
        let meta = adapter.read(&path).expect("read");
        assert!(!meta.tags.contains_key("APIC"), "B站封面来源未定，挂起不写");
        assert_eq!(meta.tags.get("title").map(String::as_str), Some("晴天"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
