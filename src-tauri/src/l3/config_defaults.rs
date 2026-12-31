//! 配置项默认值与开关语义：消费配置值，不重定义配置结构。
//! 对齐 `songgrab_core.py` 的 `DEFAULTS`（现场读 158–160 行）与
//! `ui_ng/main.py`（现场读 118–122 行）。

/// 曲库作者优先：默认开；关掉后曲库仅作兜底，不覆盖其它源作者。
pub const BILI_MUSIC_OVERRIDE_DEFAULT: bool = true;
/// 转码码率：0 = 原始音质（能 copy 就 copy，不额外有损）。
pub const AUDIO_KBPS_DEFAULT: u32 = 0;
/// 是否使用 cookies。
pub const USE_COOKIES_DEFAULT: bool = false;
/// 最低播放量门槛。
pub const MIN_PLAY_DEFAULT: u32 = 1;

// 编译期校验默认值，避免测试里对常量 assert 触发 clippy assertion_on_constant。
const _: () = assert!(BILI_MUSIC_OVERRIDE_DEFAULT);
const _: () = assert!(!USE_COOKIES_DEFAULT);

pub fn bili_music_override(value: Option<bool>) -> bool {
    value.unwrap_or(BILI_MUSIC_OVERRIDE_DEFAULT)
}

pub fn audio_kbps(value: Option<u32>) -> u32 {
    value.unwrap_or(AUDIO_KBPS_DEFAULT)
}

pub fn use_cookies(value: Option<bool>) -> bool {
    value.unwrap_or(USE_COOKIES_DEFAULT)
}

pub fn min_play(value: Option<u32>) -> u32 {
    value.unwrap_or(MIN_PLAY_DEFAULT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_py_core() {
        assert_eq!(AUDIO_KBPS_DEFAULT, 0);
        assert_eq!(MIN_PLAY_DEFAULT, 1);
    }

    #[test]
    fn missing_values_fall_back_to_defaults() {
        assert!(bili_music_override(None));
        assert_eq!(audio_kbps(None), 0);
        assert!(!use_cookies(None));
        assert_eq!(min_play(None), 1);
    }

    #[test]
    fn explicit_values_are_respected() {
        assert!(!bili_music_override(Some(false)));
        assert_eq!(audio_kbps(Some(320)), 320);
        assert!(use_cookies(Some(true)));
        assert_eq!(min_play(Some(0)), 0);
    }
}
