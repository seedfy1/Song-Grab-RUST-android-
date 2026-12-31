//! MetadataAdapter：内嵌标签归一（USLT 歌词 / APIC 封面）。
//!
//! 二进制容器（m4a/mp3）解析需要第三方 crate 或 ffmpeg，本阶段零新增 crate，
//! 因此本层只做「已解析标签 map → L0 DTO」的归一，容器解析登记为链外。

use std::collections::BTreeMap;

use crate::l0::dto::{LyricsDto, LyricsKind, SourceDto};
use crate::l0::error::{AppError, ErrorCode};

pub struct MetadataAdapter;

impl MetadataAdapter {
    /// 内嵌歌词优先：有 USLT 就归 EmbeddedUslt，缺则如实报错，不回退到 ASR。
    pub fn embedded_lyrics(
        &self,
        tags: &BTreeMap<String, String>,
        source: Option<SourceDto>,
    ) -> Result<LyricsDto, AppError> {
        let text = tags
            .get("USLT")
            .or_else(|| tags.get("lyrics"))
            .cloned()
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "无内嵌歌词 USLT"))?;
        let lang = tags.get("USLT:lang").or_else(|| tags.get("language")).cloned();
        Ok(LyricsDto {
            kind: LyricsKind::EmbeddedUslt,
            lang,
            text,
            source,
        })
    }

    /// 封面只登记「有没有」，二进制载荷解析属链外；不伪造 base64 数据。
    pub fn has_embedded_cover(&self, tags: &BTreeMap<String, String>) -> bool {
        tags.contains_key("APIC") || tags.contains_key("covr")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags_with_lyrics() -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        m.insert("USLT".to_owned(), "内嵌词".to_owned());
        m.insert("USLT:lang".to_owned(), "zh".to_owned());
        m.insert("APIC".to_owned(), "cover-bytes".to_owned());
        m
    }

    #[test]
    fn embedded_lyrics_uses_uslt_first() {
        let dto = MetadataAdapter.embedded_lyrics(&tags_with_lyrics(), None).expect("ok");
        assert_eq!(dto.kind, LyricsKind::EmbeddedUslt);
        assert_eq!(dto.text, "内嵌词");
        assert_eq!(dto.lang.as_deref(), Some("zh"));
    }

    #[test]
    fn missing_lyrics_is_not_found_not_asr() {
        let err = MetadataAdapter.embedded_lyrics(&BTreeMap::new(), None).expect_err("err");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }

    #[test]
    fn cover_presence_registered() {
        assert!(MetadataAdapter.has_embedded_cover(&tags_with_lyrics()));
        assert!(!MetadataAdapter.has_embedded_cover(&BTreeMap::new()));
    }
}
