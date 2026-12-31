//! 对齐 Go `internal/registry/quality.go`（拆自上游 `core/audio_quality.go`）。
//!
//! 只保留与「音质阶梯回退」有关的纯逻辑；无 CookieManager / 设置层 / 缓存 / 并发探测。
//! 档位表只经 `registry::choices_for` 查询，不复制任何音源内部的档位定义（静态断言 D2 同口径）。

use crate::model::{normalize_audio_quality, AudioQuality, AudioQualityOption, Song};
use crate::providers::Client;
use crate::registry;

/// `neteaseImmersiveOnlyQualities`：可返回 Audio Vivid (MP4/av3a) 流，自动回退时
/// 放到常规可播放档位之后（与上游同名变量语义一致）。
/// Go 集合 `{AudioQualityVivid, AudioQualityAtmos}`；`AudioQualityAtmos` 的规范字符串
/// 就是 `dolby`（别名 atmos/q000/dolby），对应本仓 `AudioQuality::Dolby`；
/// `AudioQuality::Atmos51`("atmos_51") 对应 Go `AudioQualityAtmos51`，不在该集合内。
pub fn is_netease_immersive_only(quality: AudioQuality) -> bool {
    matches!(quality, AudioQuality::Vivid | AudioQuality::Dolby)
}

/// `ResolveSongAudioQuality`：单曲 Extra["quality"] 覆盖 > 显式请求 > auto。
/// 上游还有「Web 设置里的源默认档位」，sidecar 无设置层，故回落 auto。
pub fn resolve_song_audio_quality(song: Option<&Song>, requested_quality: &str) -> String {
    if let Some(song) = song {
        if let Some(value) = song.extra.get("quality").and_then(|v| v.as_str()) {
            if !value.trim().is_empty() {
                return value.trim().to_owned();
            }
        }
    }
    requested_quality.trim().to_owned()
}

/// Go `neteaseAutoFallbackOrder`：netease_level / level 命中已知阶梯时只走 auto，
/// 否则按档位表顺序排除沉浸式档、最后追加 auto。
pub fn netease_auto_fallback_order(song: &Song, choices: &[AudioQualityOption]) -> Vec<AudioQuality> {
    let level = song.extra.get("netease_level").and_then(|v| v.as_str()).unwrap_or("").trim();
    let level = if level.is_empty() {
        song.extra.get("level").and_then(|v| v.as_str()).unwrap_or("").trim()
    } else {
        level
    };
    match level.to_lowercase().as_str() {
        "standard" | "higher" | "exhigh" | "lossless" | "hires" | "dolby" | "vivid"
        | "sky" | "jyeffect" | "jymaster" => return vec![AudioQuality::Auto],
        _ => {}
    }
    let mut order: Vec<AudioQuality> = choices.iter()
        .map(|o| o.value)
        .filter(|q| !is_netease_immersive_only(*q))
        .collect();
    order.push(AudioQuality::Auto);
    order
}

/// Go `preferCompatibleFallbackQualities`：仅网易把 order[1..] 里的沉浸式档后置。
pub fn prefer_compatible_fallback_qualities(source: &str, order: &[AudioQuality]) -> Vec<AudioQuality> {
    if order.len() < 2 || !source.trim().eq_ignore_ascii_case("netease") {
        return order.to_vec();
    }
    let mut playable: Vec<AudioQuality> = Vec::new();
    let mut immersive: Vec<AudioQuality> = Vec::new();
    for quality in &order[1..] {
        if is_netease_immersive_only(*quality) {
            immersive.push(*quality);
        } else {
            playable.push(*quality);
        }
    }
    if immersive.is_empty() {
        return order.to_vec();
    }
    let mut preferred = Vec::with_capacity(order.len());
    preferred.push(order[0]);
    preferred.extend(playable);
    preferred.extend(immersive);
    preferred
}

/// `AudioQualityFallbackOrder` 返回从请求档位向下的尝试顺序。
pub fn audio_quality_fallback_order(
    song: Option<&Song>,
    requested_quality: &str,
) -> Result<Vec<AudioQuality>, String> {
    let quality = resolve_song_audio_quality(song, requested_quality);
    let normalized = normalize_audio_quality(&quality)
        .ok_or_else(|| format!("unsupported audio quality: {quality}"))?;
    let is_netease = song
        .map(|s| s.source.trim().eq_ignore_ascii_case("netease"))
        .unwrap_or(false);
    if normalized == AudioQuality::Auto && !is_netease {
        return Ok(vec![AudioQuality::Auto]);
    }
    let song = song.ok_or_else(|| "song is nil".to_owned())?;
    let choices = registry::choices_for(&song.source)
        .ok_or_else(|| format!("audio quality choices are unavailable for source {}", song.source))?;
    if choices.is_empty() {
        return Err(format!("audio quality choices are unavailable for source {}", song.source));
    }
    if normalized == AudioQuality::Auto {
        return Ok(netease_auto_fallback_order(song, &choices));
    }
    if let Some(index) = choices.iter().position(|o| o.value == normalized) {
        let order: Vec<AudioQuality> = choices[index..].iter().map(|o| o.value).collect();
        return Ok(prefer_compatible_fallback_qualities(&song.source, &order));
    }
    Err(format!("audio quality {normalized} is not supported by source {}", song.source))
}

/// Go `resolveWithQualityFallback[T any]`：沿回退顺序逐档尝试，记录最后一个错误。
pub fn resolve_with_quality_fallback<T, F, V>(
    song: Option<&Song>,
    requested_quality: &str,
    resolve: F,
    valid: V,
) -> Result<T, String>
where
    T: Default,
    F: Fn(&str) -> Result<T, String>,
    V: Fn(&T) -> bool,
{
    let order = audio_quality_fallback_order(song, requested_quality)?;
    let mut last_err: Option<String> = None;
    for quality in &order {
        match resolve(quality.as_str()) {
            Ok(value) if valid(&value) => return Ok(value),
            Ok(_) => last_err = Some(format!("source returned an empty result for quality {quality}")),
            Err(err) => last_err = Some(err),
        }
    }
    let first = order.first().map(|q| q.as_str()).unwrap_or("auto");
    Err(format!(
        "audio unavailable from quality {first} downward: {}",
        last_err.unwrap_or_else(|| "no playable quality was found".to_owned())
    ))
}

/// `DownloadURLWithQualityFallback` 与上游 `downloadURLWithQualityFallback` 等价。
pub fn download_url_with_quality_fallback(
    client: &dyn Client,
    song: &Song,
    requested_quality: &str,
) -> Result<String, String> {
    resolve_with_quality_fallback(
        Some(song),
        requested_quality,
        |quality| client.get_download_url_with_quality(song, quality),
        |url: &String| !url.trim().is_empty(),
    )
}

/// `QualityOptionFor` 从档位表按规范化档位查 ext / bitrate；这是查表推导值，
/// 不是音源服务端返回的元数据（契约文档已注明）。auto 或未命中返回 None。
pub fn quality_option_for(source: &str, quality: &str) -> Option<AudioQualityOption> {
    let choices = registry::choices_for(source)?;
    let normalized = normalize_audio_quality(quality)?;
    if normalized == AudioQuality::Auto {
        return None;
    }
    choices.into_iter().find(|o| o.value == normalized)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(source: &str, extra: serde_json::Value) -> Song {
        Song {
            source: source.to_owned(),
            extra: extra.as_object().cloned().unwrap_or_default(),
            ..Song::default()
        }
    }

    #[test]
    fn extra_quality_overrides_request() {
        let s = song("qq", json!({"quality": " lossless "}));
        assert_eq!(resolve_song_audio_quality(Some(&s), "exhigh"), "lossless");
        assert_eq!(resolve_song_audio_quality(None, " auto "), "auto");
    }

    #[test]
    fn non_netease_auto_is_single_auto() {
        let s = song("qq", json!({}));
        assert_eq!(audio_quality_fallback_order(Some(&s), "auto").unwrap_or_default(),
                   vec![AudioQuality::Auto]);
    }

    #[test]
    fn netease_level_hint_short_circuits_to_auto() {
        let s = song("netease", json!({"netease_level": "exhigh"}));
        assert_eq!(netease_auto_fallback_order(&s,
            &registry::choices_for("netease").unwrap_or_default()), vec![AudioQuality::Auto]);
    }

    #[test]
    fn netease_immersive_qualities_are_moved_to_tail() {
        let order = vec![AudioQuality::Hires, AudioQuality::Vivid, AudioQuality::Lossless, AudioQuality::Dolby];
        assert_eq!(prefer_compatible_fallback_qualities("netease", &order),
            vec![AudioQuality::Hires, AudioQuality::Lossless, AudioQuality::Vivid, AudioQuality::Dolby]);
        assert_eq!(prefer_compatible_fallback_qualities("qq", &order), order);
    }

    #[test]
    fn fallback_order_starts_at_requested_and_descends() {
        let s = song("netease", json!({}));
        let order = audio_quality_fallback_order(Some(&s), "exhigh").unwrap_or_default();
        assert_eq!(order.first(), Some(&AudioQuality::Exhigh));
        assert!(order.len() > 1);
        assert!(registry::choices_for("netease").unwrap_or_default().len() >= order.len());
    }

    #[test]
    fn unsupported_quality_is_error() {
        let s = song("qq", json!({}));
        assert!(audio_quality_fallback_order(Some(&s), "not-a-quality").is_err());
    }

    #[test]
    fn quality_option_for_is_lookup_only() {
        assert!(quality_option_for("netease", "auto").is_none());
        assert!(quality_option_for("netease", "not-a-quality").is_none());
        assert_eq!(quality_option_for("netease", "320k").map(|o| o.value), Some(AudioQuality::Exhigh));
    }
}
