//! L0 · Android logcat 三 tag 埋点（S2-GO/v6，G5-6）。
//!
//! 零新增 crate 依赖：android 目标直接调 bionic `__android_log_write`；
//! 非 android 目标退化为 eprintln!，桌面门禁与编译不受影响。
//! 三个 tag 与 diag-bundle.sh / collect-v4-evidence.sh 的 logcat 过滤式逐字一致。

pub const TAG_CORE: &str = "FeiyuCore";
pub const TAG_BRIDGE: &str = "FeiyuBridge";
pub const TAG_PLAYBACK: &str = "FeiyuPlayback";

/// ANDROID_LOG_ERROR = 6（S2-GO/v6.4：HONOR MAA-AN10 / Android 17 实测 logd 丢弃 INFO/WARN，仅 ERROR 级落盘）。
#[cfg(target_os = "android")]
fn write_log(tag: &str, text: &str) {
    use std::ffi::CString;
    extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::os::raw::c_char,
                               text: *const std::os::raw::c_char) -> i32;
    }
    let t = CString::new(tag).unwrap_or_default();
    let m = CString::new(text).unwrap_or_default();
    unsafe { __android_log_write(6, t.as_ptr(), m.as_ptr()); }
}

#[cfg(not(target_os = "android"))]
fn write_log(tag: &str, text: &str) {
    eprintln!("[{tag}] {text}");
}

pub fn core(text: &str)     { write_log(TAG_CORE, text); }
pub fn bridge(text: &str)   { write_log(TAG_BRIDGE, text); }
pub fn playback(text: &str) { write_log(TAG_PLAYBACK, text); }

/// 模块初始化诊断：如实说明播放层尚未落地，不伪造播放事件。
pub fn log_init() {
    core("L1 sidecar adapter ready");
    bridge("L5 command bridge ready");
    playback("playback layer not landed yet (S3); no playback events emitted");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_match_logcat_filters() {
        assert_eq!(TAG_CORE, "FeiyuCore");
        assert_eq!(TAG_BRIDGE, "FeiyuBridge");
        assert_eq!(TAG_PLAYBACK, "FeiyuPlayback");
    }
    #[test]
    fn init_does_not_panic() { log_init(); }
}
