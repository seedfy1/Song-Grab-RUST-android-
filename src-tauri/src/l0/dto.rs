//! L0 DTO：按《指导》§6 字段口径定义；双源归一化，缺字段如实登记、不伪造。

use serde::{Deserialize, Serialize};

/// 来源统一结构：只标四个字段；B站没有音乐三件套的等价物，缺就缺、不补造。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDto {
    pub platform: String,
    pub canonical_url: String,
    pub source_id: String,
    pub fetched_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SongDto {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub size: u64,
    pub bitrate: u32,
    pub cover: String,
    pub link: String,
    /// 扩展槽：用具体 Map 类型承载，不作为层间接口类型传裸 `serde_json::Value`。
    #[serde(default)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    pub source: Option<SourceDto>,
    /// 选片判据字段：B站稿件有播放量/分P数，网易侧无播放量则留 0，不伪造。
    #[serde(default)]
    pub play: i64,
    #[serde(default)]
    pub videos: u32,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub from_music: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityDto {
    pub format: String,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
}

/// 歌词来源如实标注：内嵌 USLT / 译文 / 罗马音 / 逐字 / 字幕 srt-vtt / ASR。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LyricsKind {
    EmbeddedUslt,
    Translation,
    Romanization,
    Syllable,
    Subtitle,
    Asr,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricsDto {
    pub kind: LyricsKind,
    pub lang: Option<String>,
    pub text: String,
    pub source: Option<SourceDto>,
}

/// 试搜单项：输入行 → 候选 → 选中候选；未命中如实登记 state/note。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrialItemDto {
    pub input: String,
    pub candidates: Vec<SongDto>,
    pub chosen: Option<SongDto>,
    pub via_pick: bool,
    pub state: String,
    pub note: String,
}

/// 试搜结果：total = success + pending + failed。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrialResultDto {
    pub ok: bool,
    pub total: usize,
    pub success: usize,
    pub pending: usize,
    pub failed: usize,
    pub items: Vec<TrialItemDto>,
    pub message: String,
}

/// 下载单项：路径/状态/登记项/错误。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadItemDto {
    pub input: String,
    pub ok: bool,
    pub song: Option<SongDto>,
    pub path: String,
    pub state: String,
    pub notes: Vec<String>,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadResultDto {
    pub ok: bool,
    pub total: usize,
    pub success: usize,
    pub failed: usize,
    pub items: Vec<DownloadItemDto>,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_source() -> SourceDto {
        SourceDto {
            platform: "bilibili".to_owned(),
            canonical_url: "https://www.bilibili.com/video/BV1".to_owned(),
            source_id: "BV1".to_owned(),
            fetched_at: "2026-12-18T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn song_dto_serde_roundtrip() {
        let song = SongDto {
            id: "1".to_owned(),
            name: "星河万里".to_owned(),
            artist: "ROM邢锐".to_owned(),
            album: String::new(),
            duration: 215.5,
            size: 1_024_000,
            bitrate: 320,
            cover: String::new(),
            link: String::new(),
            extra: serde_json::Map::new(),
            source: Some(sample_source()),
            ..Default::default()
        };
        let json = serde_json::to_string(&song).unwrap();
        let back: SongDto = serde_json::from_str(&json).unwrap();
        assert_eq!(back, song);
    }

    #[test]
    fn source_has_no_music_triple() {
        let json = serde_json::to_value(sample_source()).unwrap();
        assert_eq!(json["platform"], "bilibili");
        for forbidden in ["artist", "album", "title"] {
            assert!(json.get(forbidden).is_none(), "source 不承载音乐三件套: {forbidden}");
        }
    }

    #[test]
    fn lyrics_kind_distinguishes_sources() {
        let dto = LyricsDto {
            kind: LyricsKind::EmbeddedUslt,
            lang: Some("zh".to_owned()),
            text: "词".to_owned(),
            source: None,
        };
        let json = serde_json::to_string(&dto).unwrap();
        let back: LyricsDto = serde_json::from_str(&json).unwrap();
        assert_eq!(back.kind, LyricsKind::EmbeddedUslt);
        assert!(back.source.is_none());
    }

    #[test]
    fn missing_extra_and_source_are_registered_not_faked() {
        let json = r#"{"id":"1","name":"n","artist":"a","album":"b","duration":1.0,"size":0,"bitrate":0,"cover":"","link":""}"#;
        let dto: SongDto = serde_json::from_str(json).unwrap();
        assert!(dto.extra.is_empty());
        assert!(dto.source.is_none());
    }

    #[test]
    fn quality_dto_roundtrip() {
        let q = QualityDto {
            format: "m4a".to_owned(),
            bitrate: Some(128),
            sample_rate: Some(44100),
            channels: Some(2),
        };
        let json = serde_json::to_string(&q).unwrap();
        let back: QualityDto = serde_json::from_str(&json).unwrap();
        assert_eq!(back, q);
    }
}
