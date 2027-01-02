#!/usr/bin/env bash
# S2-GO/v6 · 三 tag 生产埋点（G5-6 成立）
#
# 事实源：工单-S2-GO-v5-执行端回交.md §5/§7.4/§9：
#   `logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d` 仅 1 行 HKS 头，三 tag 0 行。
# 树内无 tauri-plugin-log（S1/v3 曾删 log:default 因插件未装），故零新增 crate 依赖：
#   #[cfg(target_os="android")] 直接 extern "C" 调 bionic 的 __android_log_write；
#   非 android 目标退化为 eprintln!，桌面编译/门禁不受影响。
#
# 落点（如实、不伪造业务事件）：
#   FeiyuCore     ← l1/music_dl_sidecar.rs 的 call() 入口（command + source）
#   FeiyuBridge   ← l5/commands.rs 的 multi_adapter()（装配桥）
#   FeiyuPlayback ← 模块初始化时一条「播放层 S3 未落地」如实诊断（不假造播放事件）
#
# 幂等：已有 l0/android_log.rs 与插桩标记则不重复写。不新增错误码、不动契约真相。
# 用法：bash scripts/add-log-tags.sh
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$ROOT"
LIB=src-tauri/src/lib.rs
SIDE=src-tauri/src/l1/music_dl_sidecar.rs
CMD=src-tauri/src/l5/commands.rs
MOD=src-tauri/src/l0/android_log.rs
LOG="${FEIYU_TAGS_LOG:-$ROOT/log-tags.log}"
: > "$LOG"
say(){ echo "$*" | tee -a "$LOG"; }
say "LOG_TAGS_BEGIN"

for f in "$LIB" "$SIDE" "$CMD"; do
  [ -f "$f" ] || { say "FATAL_MISSING=$f"; say "TAGS_EXIT=2"; exit 2; }
done

if [ ! -f "$MOD" ]; then
mkdir -p "$(dirname "$MOD")"
cat > "$MOD" <<'RSEOF'
//! L0 · Android logcat 三 tag 埋点（S2-GO/v6，G5-6）。
//!
//! 零新增 crate 依赖：android 目标直接调 bionic `__android_log_write`；
//! 非 android 目标退化为 eprintln!，桌面门禁与编译不受影响。
//! 三个 tag 与 diag-bundle.sh / collect-v4-evidence.sh 的 logcat 过滤式逐字一致。

pub const TAG_CORE: &str = "FeiyuCore";
pub const TAG_BRIDGE: &str = "FeiyuBridge";
pub const TAG_PLAYBACK: &str = "FeiyuPlayback";

/// ANDROID_LOG_INFO = 4。
#[cfg(target_os = "android")]
fn write_log(tag: &str, text: &str) {
    use std::ffi::CString;
    extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::os::raw::c_char,
                               text: *const std::os::raw::c_char) -> i32;
    }
    let t = CString::new(tag).unwrap_or_default();
    let m = CString::new(text).unwrap_or_default();
    unsafe { __android_log_write(4, t.as_ptr(), m.as_ptr()); }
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
RSEOF
  say "CREATED=$MOD（零新增 crate 依赖，bionic __android_log_write）"
else
  say "ALREADY_EXISTS=$MOD"
fi

python3 - "$LIB" "$SIDE" "$CMD" <<'PY' | tee -a "$LOG"
import pathlib,sys
lib,side,cmd=[pathlib.Path(p) for p in sys.argv[1:]]

# 1 lib.rs 声明 pub mod（紧跟其它 pub mod l0 段之后插一行，幂等）
s=lib.read_text(encoding='utf-8'); orig=s
if 'pub mod android_log;' not in s:
    anchor='pub mod l0;'
    assert anchor in s, 'lib.rs 找不到 pub mod l0;'
    s=s.replace(anchor, anchor+'\npub mod android_log;',1)
    if s!=orig: lib.write_text(s,encoding='utf-8'); print('LIB_MOD_DECL=added pub mod android_log;')
else: print('LIB_MOD_DECL=already')

# 2 FeiyuCore：call() 入口如实记 command + source
s=side.read_text(encoding='utf-8'); orig=s
anchor='    pub fn call(&self, command: &str, extra: &[&str]) -> Result<Envelope, AppError> {'
if anchor in s and 'android_log::core' not in s:
    probe='        crate::android_log::core(&format!("call command={} source={}", command, self.source));\n'
    s=s.replace(anchor, anchor+'\n'+probe,1)
    side.write_text(s,encoding='utf-8'); print('TAG_CORE=inserted at music_dl_sidecar::call')
else: print('TAG_CORE=already or anchor missing')

# 3 FeiyuBridge：multi_adapter 装配桥
s=cmd.read_text(encoding='utf-8'); orig=s
idx=s.find('fn multi_adapter(')
if idx>=0 and 'android_log::bridge' not in s:
    brace=s.find('{',idx); insert=brace+1
    probe='\n    crate::android_log::bridge(&format!("multi_adapter source={}", source));'
    s=s[:insert]+probe+s[insert:]
    cmd.write_text(s,encoding='utf-8'); print('TAG_BRIDGE=inserted at multi_adapter')
else: print('TAG_BRIDGE=already or anchor missing')

# 4 三 tag 齐备守卫
s2=(lib.read_text()+side.read_text()+cmd.read_text()+pathlib.Path('src-tauri/src/l0/android_log.rs').read_text())
for t in ['FeiyuCore','FeiyuBridge','FeiyuPlayback']:
    assert t in s2, f'缺 tag {t}'
print('TAGS_PRESENT=3/3')
PY
PY_EXIT=${PIPESTATUS[0]}
say "PYTHON_EXIT=$PY_EXIT"
[ "$PY_EXIT" -eq 0 ] || { say "TAGS_EXIT=$PY_EXIT"; exit "$PY_EXIT"; }

# 5 log_init 接线：在 lib.rs 的 setup/run 里调一次（幂等，找不到锚点就如实报，让执行端补）
python3 - "$LIB" <<'PY' | tee -a "$LOG"
import pathlib,sys
p=pathlib.Path(sys.argv[1]); s=p.read_text(encoding='utf-8')
if 'android_log::log_init()' in s:
    print('LOG_INIT=already wired')
else:
    # 组合根里 AppState::default 之后、Builder 之前是安全落点；找不到就留证据不硬插
    anchor='pub fn run() {'
    if anchor in s:
        s=s.replace(anchor, anchor+'\n    crate::android_log::log_init();',1)
        p.write_text(s,encoding='utf-8'); print('LOG_INIT=wired at组合根 run() 开头')
    else:
        print('LOG_INIT_ANCHOR_NOT_FOUND=需执行端在组合根 run() 调用一次 android_log::log_init()（如实，不硬插）')
PY
say "NOTE=__android_log_write 链接需 liblog；若报 undefined symbol 单列一轮查 -llog，不同时改两处"
say "NOTE=本脚本不新增 FEIYU_* 错误码、不动 contracts/ 与生成物、不动 Cargo.toml"
say "TAGS_OK"
