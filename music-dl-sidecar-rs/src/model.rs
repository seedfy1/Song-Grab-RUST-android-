//! 对齐 Go `github.com/guohuiyuan/music-lib/model` 的 JSON 原样结构。
//!
//! 字段不重命名、不做领域规则；`serde(default)` 对齐 Go `json.Unmarshal` 的零值行为，
//! `omitempty` 字段按 Go 侧 tag 跳过零值（`json:"is_vip,omitempty"` 等）。
//! `AudioQuality` 的规范值与别名口径对齐 Go `model.NormalizeAudioQuality`
//! （别名表与本体 `src-tauri/src/l1/netease_resolve.rs::normalize_quality` 同源）。

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

pub type Extra = Map<String, Value>;

fn is_zero_i32(v: &i32) -> bool { *v == 0 }
fn is_zero_u64(v: &u64) -> bool { *v == 0 }
fn is_false(v: &bool) -> bool { !*v }
fn is_empty_str(v: &str) -> bool { v.is_empty() }
fn is_empty_extra(v: &Extra) -> bool { v.is_empty() }

/// `model.Song`：契约第 5 节列出的 13 个字段原样保留。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Song {
    #[serde(default)] pub id: String,
    #[serde(default)] pub name: String,
    #[serde(default)] pub artist: String,
    #[serde(default)] pub album: String,
    /// 对齐 Go `model.Song.Duration`（int，秒）；本体 `SidecarSong.duration: f64` 能接收整数 JSON。
    #[serde(default)] pub duration: i64,
    #[serde(default, skip_serializing_if = "is_zero_u64")] pub size: u64,
    #[serde(default, skip_serializing_if = "is_zero_i32")] pub bitrate: i32,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub source: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub url: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub ext: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub cover: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub link: String,
    #[serde(default, skip_serializing_if = "is_empty_extra")] pub extra: Extra,
    #[serde(default, skip_serializing_if = "is_false")] pub is_vip: bool,
}

/// `model.Playlist`：与 music-lib/model 的 JSON 原样结构一致（缺字段为零值）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    #[serde(default)] pub id: String,
    #[serde(default)] pub name: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub cover: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub description: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub creator: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")] pub song_count: u64,
    #[serde(default, skip_serializing_if = "is_empty_extra")] pub extra: Extra,
}

/// `model.TopList`。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TopList {
    #[serde(default)] pub id: String,
    #[serde(default)] pub name: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub cover: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub description: String,
    #[serde(default, skip_serializing_if = "is_empty_extra")] pub extra: Extra,
}

/// `model.PlaylistCategory`。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlaylistCategory {
    #[serde(default)] pub id: String,
    #[serde(default)] pub name: String,
    #[serde(default, skip_serializing_if = "is_empty_extra")] pub extra: Extra,
}

/// `model.AudioQualityOption`：json tag 取自随包 Go 二进制内符号
/// （`json:"value"` / `json:"label"` / `json:"format"` / `json:"bitrate"`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AudioQualityOption {
    #[serde(default)] pub value: AudioQuality,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub label: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub format: String,
    #[serde(default, skip_serializing_if = "is_zero_i32")] pub bitrate: i32,
}

/// `model.QRLoginSession`：`json:"expires_at,omitempty"`。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct QrLoginSession {
    #[serde(default)] pub key: String,
    #[serde(default)] pub url: String,
    #[serde(default, skip_serializing_if = "is_zero_i64")] pub expires_at: i64,
}

fn is_zero_i64(v: &i64) -> bool { *v == 0 }

/// `model.QRLoginResult`：cookie 只用于写文件，绝不进 message / 日志。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct QrLoginResult {
    #[serde(default)] pub status: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub message: String,
    #[serde(default, skip_serializing_if = "is_empty_str")] pub cookie: String,
}

/// Go `model.AudioQuality` 的规范值集合；字符串形态与 JSON 一致。
///
/// 与 Go `model.NormalizeAudioQuality` 常量一一对应（别名表移植自
/// 本体 `src-tauri/src/l1/netease_resolve.rs::normalize_quality`）：
/// `Dolby`("dolby") ≡ Go `AudioQualityAtmos`（别名 atmos/q000/dolby），
/// `Atmos51`("atmos_51") ≡ Go `AudioQualityAtmos51`（别名 spatial_51/5.1/q001），
/// `Sky`("sky") ≡ `AudioQualitySpatial`，`Jymaster`("jymaster") ≡ `AudioQualityMaster`。
/// 因此 `quality.rs::is_netease_immersive_only(Vivid|Dolby)` 与 Go 的
/// `neteaseImmersiveOnlyQualities{Vivid, Atmos}` 是同一组规范值。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AudioQuality {
    #[default]
    Auto,
    Preview,
    Low,
    Standard,
    Higher,
    Exhigh,
    Lossless,
    Hires,
    Ultra,
    Sky,
    Vivid,
    Dolby,
    Atmos51,
    Jymaster,
}

impl AudioQuality {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Preview => "preview",
            Self::Low => "low",
            Self::Standard => "standard",
            Self::Higher => "higher",
            Self::Exhigh => "exhigh",
            Self::Lossless => "lossless",
            Self::Hires => "hires",
            Self::Ultra => "ultra",
            Self::Sky => "sky",
            Self::Vivid => "vivid",
            Self::Dolby => "dolby",
            Self::Atmos51 => "atmos_51",
            Self::Jymaster => "jymaster",
        }
    }
}

impl std::fmt::Display for AudioQuality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for AudioQuality {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AudioQuality {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        // 对齐 Go `model.NormalizeAudioQuality` 的 ok=false 调用方：未知值报错，不静默回落 Auto。
        normalize_audio_quality(&s)
            .ok_or_else(|| <D::Error as serde::de::Error>::custom(format!("unknown audio quality: {s}")))
    }
}

/// 对齐 Go `model.NormalizeAudioQuality`：规范值与码率别名归一；未知返回 None。
/// 别名表逐项对齐本体 `netease_resolve.rs::normalize_quality`（同一 Go 函数的 Rust 移植）。
pub fn normalize_audio_quality(value: &str) -> Option<AudioQuality> {
    match value.trim().to_lowercase().as_str() {
        "auto" | "" => Some(AudioQuality::Auto),
        "preview" | "sample" | "trial" | "try" => Some(AudioQuality::Preview),
        "low" | "64" | "64k" | "lq" => Some(AudioQuality::Low),
        "standard" | "128" | "128k" | "m500" | "pq" => Some(AudioQuality::Standard),
        "higher" | "192" | "192k" | "medium" => Some(AudioQuality::Higher),
        "high" | "320" | "320k" | "m800" | "hq" | "exhigh" | "highest" => Some(AudioQuality::Exhigh),
        "lossless" | "flac" | "f000" => Some(AudioQuality::Lossless),
        "hires" | "hi_res" | "hi-res" | "24bit" | "sq" | "zq" | "zq24" => Some(AudioQuality::Hires),
        "ultra" | "640" | "640k" | "ogg" | "o801" => Some(AudioQuality::Ultra),
        "spatial" | "sky" | "jyeffect" => Some(AudioQuality::Sky),
        "vivid" => Some(AudioQuality::Vivid),
        "atmos" | "q000" | "dolby" => Some(AudioQuality::Dolby),
        "atmos_51" | "spatial_51" | "5.1" | "q001" => Some(AudioQuality::Atmos51),
        "master" | "ai00" | "zq32" | "jymaster" => Some(AudioQuality::Jymaster),
        _ => None,
    }
}

/// 空列表输出 `[]` 而非 `null`：对齐 Go `songsOrEmpty` / `playlistsOrEmpty`。
pub fn songs_or_empty(list: Option<Vec<Song>>) -> Vec<Song> {
    list.unwrap_or_default()
}

pub fn playlists_or_empty(list: Option<Vec<Playlist>>) -> Vec<Playlist> {
    list.unwrap_or_default()
}

/// `--limit` 语义：0 或超过长度时原样返回；对齐 Go `limitSongs`。
pub fn limit_songs(list: Vec<Song>, limit: i64) -> Vec<Song> {
    if limit > 0 && (limit as usize) < list.len() {
        list[..limit as usize].to_vec()
    } else {
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_aliases_match_go_normalize_audio_quality() {
        assert_eq!(normalize_audio_quality(""), Some(AudioQuality::Auto));
        assert_eq!(normalize_audio_quality("320k"), Some(AudioQuality::Exhigh));
        assert_eq!(normalize_audio_quality("EXHIGH"), Some(AudioQuality::Exhigh));
        assert_eq!(normalize_audio_quality("dolby"), Some(AudioQuality::Dolby));
        assert_eq!(normalize_audio_quality("jymaster"), Some(AudioQuality::Jymaster));
        assert_eq!(normalize_audio_quality("not-a-quality"), None);
    }

    #[test]
    fn audio_quality_variants_match_go_constants() {
        // Go AudioQualityAtmos 的规范字符串为 dolby；atmos 是其别名。
        assert_eq!(normalize_audio_quality("atmos"), normalize_audio_quality("dolby"));
        assert_eq!(normalize_audio_quality("dolby"), Some(AudioQuality::Dolby));
        assert_eq!(normalize_audio_quality("atmos_51"), Some(AudioQuality::Atmos51));
        assert_eq!(normalize_audio_quality("q001"), Some(AudioQuality::Atmos51));
        assert_eq!(normalize_audio_quality("jymaster"), Some(AudioQuality::Jymaster));
        assert_eq!(AudioQuality::Dolby.as_str(), "dolby");
        assert_eq!(AudioQuality::Atmos51.as_str(), "atmos_51");
    }

    #[test]
    fn omitempty_zero_fields_are_skipped() {
        let song = Song::default();
        let v = serde_json::to_value(&song).unwrap_or_default();
        assert!(v.get("is_vip").is_none());
        assert!(v.get("bitrate").is_none());
        assert_eq!(v.get("id").and_then(Value::as_str), Some(""));
    }

    #[test]
    fn limit_songs_keeps_zero_as_source_decides() {
        let list = vec![Song { id: "1".into(), ..Song::default() }, Song { id: "2".into(), ..Song::default() }];
        assert_eq!(limit_songs(list.clone(), 0).len(), 2);
        assert_eq!(limit_songs(list.clone(), 1).len(), 1);
        assert_eq!(limit_songs(list, 99).len(), 2);
    }
}
