//! L2 本层最小 DTO（推导项，非《指导》原文）。
//!
//! L0 对外只列 `SongDto` / `QualityDto` / `SourceDto` / `LyricsDto`；
//! `SongQuery` / `MetadataDto` / `DownloadOutcome` 在 L0 不存在，按《指导》84 行
//! 「L2 端口层只放 trait 与 DTO」落在本层，不扩 L0。

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::l0::dto::QualityDto;

/// 解析查询条件：只带必要字段，不复制 `SongDto` 全字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongQuery {
    pub name: String,
    pub artist: Option<String>,
}

impl SongQuery {
    pub fn new(name: &str, artist: Option<&str>) -> Self {
        Self {
            name: name.to_owned(),
            artist: artist.map(str::to_owned),
        }
    }
}

/// 只读探测结果：时长 / 质量信息 / 标签（标签原样上抛，不补数）。
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataDto {
    pub duration: f64,
    pub quality: QualityDto,
    pub tags: BTreeMap<String, String>,
}

/// 落盘结果：路径 + info 字段（沿用「URL → 落盘 → 元数据固化」链）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOutcome {
    pub path: PathBuf,
    pub info: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_query_keeps_artist_optional() {
        let q = SongQuery::new("星河万里", None);
        assert_eq!(q.name, "星河万里");
        assert!(q.artist.is_none());
        let q2 = SongQuery::new("星河万里", Some("ROM邢锐"));
        assert_eq!(q2.artist.as_deref(), Some("ROM邢锐"));
    }

    #[test]
    fn metadata_and_outcome_carry_no_raw_json_value() {
        let quality = QualityDto {
            format: "m4a".to_owned(),
            bitrate: Some(128),
            sample_rate: Some(44100),
            channels: Some(2),
        };
        let mut tags = BTreeMap::new();
        tags.insert("title".to_owned(), "星河万里".to_owned());
        let meta = MetadataDto {
            duration: 215.5,
            quality,
            tags,
        };
        assert_eq!(meta.duration, 215.5);
        assert_eq!(meta.tags.get("title").map(String::as_str), Some("星河万里"));

        let mut info = BTreeMap::new();
        info.insert("source".to_owned(), "resolved".to_owned());
        let outcome = DownloadOutcome {
            path: PathBuf::from("out.m4a"),
            info,
        };
        assert_eq!(outcome.path.to_string_lossy(), "out.m4a");
        assert_eq!(outcome.info.get("source").map(String::as_str), Some("resolved"));
    }
}
