#!/usr/bin/env bash
# S2-GO/v6 · 生产装配切换：InProcessRunner → StdCommandRunner
#
# 事实源：工单-S2-GO-v5-执行端回交.md §5/§8/§9。
#   v4 已把 embedded_sidecar.rs 的 ensure_program() 接成 ApplicationInfo.nativeLibraryDir
#   经 JNI/Context 取路径（commit 4ad8c7b71e4b，+53 −1）；
#   但 lib.rs:85-91 与 l5/commands.rs:674-677 仍是 InProcessRunner::default()，
#   for_source 的 program 入参被进程内 runner 忽略 → 业务没走 Go ELF。
#
# 本脚本只改两个文件的 7 处锚点（lib.rs 4 / commands.rs 3），把 runner 换成
# StdCommandRunner；program 仍由 ensure_program() 提供，v4 接线的 nativeLibraryDir
# 路径从此真正传给 Command::new(program)。不覆盖 v4 接线文件，不新增依赖。
#
# 幂等：已切换时打印 SWITCH_ALREADY_DONE 并退 0；不改契约真相、不改 Cargo.toml。
# 用法：bash scripts/switch-to-std-runner.sh
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$ROOT"
LIB=src-tauri/src/lib.rs
CMD=src-tauri/src/l5/commands.rs
ES=src-tauri/src/l1/embedded_sidecar.rs
LOG="${FEIYU_SWITCH_LOG:-$ROOT/runner-switch.log}"
: > "$LOG"
say(){ echo "$*" | tee -a "$LOG"; }
say "RUNNER_SWITCH_BEGIN"
say "ROOT=$ROOT"

# --- 前置断言 1：v4 接线必须在场（否则切了也没路径可用） ---
for f in "$LIB" "$CMD" "$ES"; do
  [ -f "$f" ] || { say "FATAL_MISSING=$f"; say "SWITCH_EXIT=2"; exit 2; }
done
if ! grep -q 'nativeLibraryDir' "$ES"; then
  say "FATAL_V4_WIRING_ABSENT=1"
  say "DETAIL=$ES 无 nativeLibraryDir；先落 v4 接线（commit 4ad8c7b71e4b 口径），不要在无路径的树上切 runner"
  say "SWITCH_EXIT=2"; exit 2
fi
say "V4_WIRING_PRESENT=nativeLibraryDir in $ES"
# v6.1 修正：不再把「文件里存在 rust:// 常量」等同于「ensure_program 返回 rust://」。
# 真实树 v4 接线（commit 4ad8c7b71e4b）保留 RUST_IN_PROCESS_PROGRAM 作**非 Android 回落标识**，
# Android 分支先读 nativeLibraryDir 并 candidate.is_file() 后返回真实 .so 路径。
# 故改为结构校验 ensure_program() 函数体：android cfg 分支 / nativeLibraryDir /
# candidate.is_file() / join(GO_SIDECAR_FILE_NAME) / candidate 返回早于 rust:// 回落。
# 纯验证树仍由上面的 FATAL_V4_WIRING_ABSENT 拦下；伪造树由本断言拦下。
python3 - "$ES" <<'PYCHECK' | tee -a "$LOG"
import pathlib,sys
p=pathlib.Path(sys.argv[1]); s=p.read_text(encoding='utf-8')
i=s.find('pub fn ensure_program(')
if i<0:
    print('CHECK=ensure_program 函数不存在'); sys.exit(2)
b=s.find('{',i); depth=0; j=b
while j<len(s):
    if s[j]=='{': depth+=1
    elif s[j]=='}':
        depth-=1
        if depth==0: break
    j+=1
body=s[b:j+1]
android = ('cfg(target_os = "android")' in body) or ('android_native_library_dir' in body)
dirpath = ('nativeLibraryDir' in s) or ('native_library_dir' in body) or ('android_native_library_dir' in body)
isfile  = 'is_file()' in body
joined  = ('join(' in body) and (('GO_SIDECAR_FILE_NAME' in body) or ('libmusic-dl-sidecar.so' in s))
p_cand  = min([x for x in [body.find('return candidate'), body.find('candidate.to_string_lossy')] if x>=0], default=-1)
p_fb    = body.find('RUST_IN_PROCESS_PROGRAM')
order   = p_cand>=0 and (p_fb<0 or p_cand<p_fb)
print('CHECK android_branch=%s nativeLibraryDir=%s candidate_is_file=%s join_so_name=%s candidate_before_fallback=%s'
      % (android, dirpath, isfile, joined, order))
if not (android and dirpath and isfile and joined and order):
    sys.exit(2)
# rust:// 常量出现是允许的，但必须只作回落；若 body 里把它直接当返回值且无 candidate 返回，上面已拦
print('WIRING_SHAPE=ensure_program android 分支返回 nativeLibraryDir/<so>（is_file 守卫）；RUST_IN_PROCESS_PROGRAM 仅非 Android 回落常量')
PYCHECK
CASE=${PIPESTATUS[0]}
[ "$CASE" -eq 0 ] || {
  say "FATAL_STILL_IN_PROCESS_MARKER=1"
  say "DETAIL=ensure_program 的 Android 分支未返回 nativeLibraryDir 下的真实 .so 路径（rust:// 会变成 Command::new 的可执行路径）"
  say "SWITCH_EXIT=2"; exit 2
}

# --- 前置断言 2：StdCommandRunner 实现存在 ---
test -f src-tauri/src/l1/process_runner.rs \
  && grep -q 'pub struct StdCommandRunner' src-tauri/src/l1/process_runner.rs \
  || { say "FATAL_STD_RUNNER_MISSING"; say "SWITCH_EXIT=2"; exit 2; }
say "STD_RUNNER_IMPL=l1/process_runner.rs (Command::new 唯一允许点)"

python3 - "$LIB" "$CMD" <<'PY' | tee -a "$LOG"
import pathlib,sys
paths=[pathlib.Path(p) for p in sys.argv[1:]]
OLD='use crate::l1::rust_sidecar_runner::InProcessRunner;'
NEW='use crate::l1::process_runner::StdCommandRunner;'
total=0
for p in paths:
    s=p.read_text(encoding='utf-8'); orig=s
    n_use=s.count(OLD); n_type=s.count('InProcessRunner')
    # 顺序要紧：先整行换 use 路径，再替换剩余类型名，否则 use 会指到错误模块
    s=s.replace(OLD,NEW)
    s=s.replace('InProcessRunner','StdCommandRunner')
    if s!=orig:
        p.write_text(s,encoding='utf-8'); total+=1
        print(f'SWITCHED={p} use_lines={n_use} in_process_refs={n_type}')
        for i,l in enumerate(s.splitlines(),1):
            if 'StdCommandRunner' in l: print(f'  {p}:{i}: {l.strip()}')
    else:
        print(f'SWITCH_ALREADY_DONE={p} (in_process_refs={n_type})')
    assert 'InProcessRunner' not in s, f'残留 InProcessRunner in {p}'
    assert 'rust_sidecar_runner::StdCommandRunner' not in s, f'use 路径错指 rust_sidecar_runner in {p}'
print(f'SWITCH_FILES_CHANGED={total}')
PY
PY_EXIT=${PIPESTATUS[0]}
say "PYTHON_EXIT=$PY_EXIT"
[ "$PY_EXIT" -eq 0 ] || { say "SWITCH_EXIT=$PY_EXIT"; exit "$PY_EXIT"; }

# --- 后置守卫：类型参数 / 装配点全部换掉，且没碰 v4 接线 ---
for f in "$LIB" "$CMD"; do
  if grep -q 'InProcessRunner' "$f"; then say "FATAL_RESIDUAL=$f"; say "SWITCH_EXIT=3"; exit 3; fi
done
grep -q 'nativeLibraryDir' "$ES" || { say "FATAL_WIRING_LOST"; say "SWITCH_EXIT=3"; exit 3; }
say "GUARD=lib.rs/commands.rs 无 InProcessRunner 残留；embedded_sidecar.rs 接线未动"
say "PROGRAM_SOURCE=ensure_program() -> nativeLibraryDir/libmusic-dl-sidecar.so（v4 接线）"
say "NOTE=本脚本只切 runner 类型；cgo ELF 进包由 pack-cgo-elf.sh，三 tag 由 add-log-tags.sh"
say "SWITCH_OK"
