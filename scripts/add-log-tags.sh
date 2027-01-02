#!/usr/bin/env bash
# S2-GO/v6.3 · 修三 tag 埋点的模块声明落点（E0583 自纠）+ 保持 L0 分层
#
# 事实源：工单-S2-GO-v6.2-执行端回交.md §5/§6.1/§7/§8。
#   v6 的 add-log-tags.sh 把文件写在 src-tauri/src/l0/android_log.rs，
#   却在 crate 根 src-tauri/src/lib.rs 插 `pub mod android_log;`；
#   Rust 对 crate 根声明只找 src/android_log.rs 或 src/android_log/mod.rs →
#   CI cargo check 报 error[E0583]: file not found for module `android_log`，
#   `crate::android_log::*` 三处探针与 log_init() 从未编译过，无 APK。
#   本地 gate.sh 与 TAGS_PRESENT=3/3 只做文本检查、不实编，故未暴露。
#
# 修法（工单 §8 方案 A，保持 L0 分层，三处探针逐字不动）：
#   src-tauri/src/l0/mod.rs  幂等增 `pub mod android_log;`
#   src-tauri/src/lib.rs     把 `pub mod android_log;` 改为 `pub use l0::android_log;`
#                            （crate 根重导出，故 `crate::android_log::core/bridge/playback`
#                              与 `crate::android_log::log_init()` 仍解析，无需改探针）
#
# 关键：本脚本对**已跑过 v6/v6.1/v6.2 的真实树**是自纠 —— 复跑即可把错误的
#   crate 根声明换成重导出，不要求执行端手改业务代码、不覆盖任何业务文件。
# 幂等：复跑不重复插；不新增错误码、不动契约真相/生成物、不动 Cargo.toml。
# 用法：bash scripts/add-log-tags.sh
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$ROOT"
LIB=src-tauri/src/lib.rs
SIDE=src-tauri/src/l1/music_dl_sidecar.rs
CMD=src-tauri/src/l5/commands.rs
L0MOD=src-tauri/src/l0/mod.rs
MOD=src-tauri/src/l0/android_log.rs
LOG="${FEIYU_TAGS_LOG:-$ROOT/log-tags.log}"
: > "$LOG"
say(){ echo "$*" | tee -a "$LOG"; }
say "LOG_TAGS_BEGIN"
say "FIX=v6.3 module declaration landing (E0583 self-heal), scheme A keep L0 layering"

for f in "$LIB" "$SIDE" "$CMD" "$L0MOD"; do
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

python3 - "$LIB" "$SIDE" "$CMD" "$L0MOD" "$MOD" <<'PY' | tee -a "$LOG"
import pathlib,sys
lib,side,cmd,l0mod,mod=[pathlib.Path(p) for p in sys.argv[1:]]

# ---- 1) 修落点：l0/mod.rs 声明模块；lib.rs 用 pub use 重导出（A 方案） ----
s=l0mod.read_text(encoding='utf-8'); orig=s
if 'pub mod android_log;' not in s:
    # 紧跟现有 pub mod 段之后插一行，保持 L0 分层与字典序观感
    anchor='pub mod source_catalog;'
    if anchor not in s:
        anchor='pub mod config;'
    assert anchor in s, 'l0/mod.rs 找不到 pub mod 锚点'
    s=s.replace(anchor, anchor+'\npub mod android_log;',1)
    l0mod.write_text(s,encoding='utf-8')
    print('L0_MOD_DECL=added pub mod android_log; to '+str(l0mod))
else: print('L0_MOD_DECL=already')

s=lib.read_text(encoding='utf-8'); orig=s
if 'pub mod android_log;' in s:
    # v6/v6.1/v6.2 真实树的错误落点 → 自纠为重导出
    s=s.replace('pub mod android_log;','pub use l0::android_log;',1)
    lib.write_text(s,encoding='utf-8')
    print('LIB_REEXPORT=replaced crate-root pub mod android_log; -> pub use l0::android_log;')
elif 'pub use l0::android_log;' in s:
    print('LIB_REEXPORT=already')
else:
    anchor='pub mod l0;'
    assert anchor in s, 'lib.rs 找不到 pub mod l0;'
    s=s.replace(anchor, anchor+'\npub use l0::android_log;',1)
    lib.write_text(s,encoding='utf-8')
    print('LIB_REEXPORT=added pub use l0::android_log;')

# ---- 2) 三 tag 探针：逐字不动，只在缺失时补（兼容全新树） ----
s=side.read_text(encoding='utf-8')
anchor='    pub fn call(&self, command: &str, extra: &[&str]) -> Result<Envelope, AppError> {'
if anchor in s and 'android_log::core' not in s:
    probe='        crate::android_log::core(&format!("call command={} source={}", command, self.source));\n'
    s=s.replace(anchor, anchor+'\n'+probe,1)
    side.write_text(s,encoding='utf-8'); print('TAG_CORE=inserted at music_dl_sidecar::call')
else: print('TAG_CORE=already or anchor missing')

s=cmd.read_text(encoding='utf-8')
idx=s.find('fn multi_adapter(')
if idx>=0 and 'android_log::bridge' not in s:
    brace=s.find('{',idx); insert=brace+1
    probe='\n    crate::android_log::bridge(&format!("multi_adapter source={}", source));'
    s=s[:insert]+probe+s[insert:]
    cmd.write_text(s,encoding='utf-8'); print('TAG_BRIDGE=inserted at multi_adapter')
else: print('TAG_BRIDGE=already or anchor missing')

# ---- 3) 落点一致性守卫（比 TAGS_PRESENT 强：路径与声明必须同层） ----
s=lib.read_text(encoding='utf-8'); m=l0mod.read_text(encoding='utf-8')
assert mod.exists(), 'l0/android_log.rs 不存在'
assert 'pub mod android_log;' in m, 'l0/mod.rs 缺模块声明'
assert 'pub use l0::android_log;' in s, 'lib.rs 缺 crate 根重导出'
assert 'pub mod android_log;' not in s, 'lib.rs 仍残留 crate 根 pub mod（E0583 根因）'
assert 'src-tauri/src/l0/android_log.rs' not in s, 'lib.rs 不应出现文件路径'
print('MODULE_LAYOUT=l0/mod.rs:pub mod android_log; + lib.rs:pub use l0::android_log; + 文件在 l0/')

s2=(s+side.read_text(encoding='utf-8')+cmd.read_text(encoding='utf-8')+mod.read_text(encoding='utf-8'))
for t in ['FeiyuCore','FeiyuBridge','FeiyuPlayback']:
    assert t in s2, f'缺 tag {t}'
print('TAGS_PRESENT=3/3')
PY
PY_EXIT=${PIPESTATUS[0]}
say "PYTHON_EXIT=$PY_EXIT"
[ "$PY_EXIT" -eq 0 ] || { say "TAGS_EXIT=$PY_EXIT"; exit "$PY_EXIT"; }

# 4 log_init 接线：组合根 run() 开头调一次（幂等；找不到锚点就如实报，让执行端补）
python3 - "$LIB" <<'PY' | tee -a "$LOG"
import pathlib,sys
p=pathlib.Path(sys.argv[1]); s=p.read_text(encoding='utf-8')
if 'android_log::log_init()' in s:
    print('LOG_INIT=already wired')
else:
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
