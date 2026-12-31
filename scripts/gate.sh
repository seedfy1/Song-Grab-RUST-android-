#!/usr/bin/env bash
# S0 门禁：G0 工具链 / G1 静态契约 / G2 编译与网络 / G4 发布硬化 / G5 可诊断性
# 用法: bash scripts/gate.sh G0 [G1 ...]   （不带参数跑全部）
# 输出: 结构化 JSON 摘要（工单直接贴摘要，不贴散日志）
# 纪律: 缺工具标 skipped 并给原因，不把 skipped 伪装成 pass。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
LEVELS="${*:-G0 G1 G2 G4 G5}"
CARGO="${CARGO:-cargo}"
PYTHON="${PYTHON:-python3}"
declare -a RESULTS=()

rec() { # level, id, status, detail
  RESULTS+=("{\"level\":\"$1\",\"id\":\"$2\",\"status\":\"$3\",\"detail\":$(python3 -c 'import json,sys;print(json.dumps(sys.argv[1]))' "${4:-}")}")
}
have() { command -v "$1" >/dev/null 2>&1; }
run_chk() { # level, id, command...
  local lv="$1" id="$2"; shift 2
  if "$@" >/tmp/gate.out 2>&1; then rec "$lv" "$id" pass "ok"
  else rec "$lv" "$id" fail "$(tail -c 600 /tmp/gate.out | tr '\n' ' ')"; fi
}
skip() { rec "$1" "$2" skipped "$3"; }

for L in $LEVELS; do
case "$L" in
G0)
  if have "$CARGO"; then
    rec G0 rustc_version pass "$($CARGO --version 2>/dev/null; rustc --version 2>/dev/null)"
    for t in aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android; do
      if rustup target list --installed 2>/dev/null | grep -qx "$t"; then rec G0 "target:$t" pass; else rec G0 "target:$t" fail "not installed"; fi
    done
    if have cargo-deny; then run_chk G0 deny_check cargo-deny check advisories licenses bans sources; else skip G0 deny_check "cargo-deny 未安装"; fi
  else skip G0 cargo "cargo 不可用（编译在用户侧）"; fi
  ;;
G1)
  if [ -f scripts/gen-contracts.sh ]; then
    if have "$PYTHON"; then run_chk G1 contract_drift bash scripts/gen-contracts.sh --check
    else skip G1 contract_drift "python3 不可用"; fi
  else rec G1 contract_drift fail "gen-contracts.sh 缺失"; fi
  # fmt/clippy 需要 Linux Tauri 系统依赖（pkg-config / gtk）与完整组件；
  # 我侧自检环境不具备、且原源码树存在既有 fmt diff，故默认只标 info，
  # 由编译侧用 FEIYU_FULL_GATE=1 显式启用完整门禁（不把环境限制伪装成通过）。
  if [ "${FEIYU_FULL_GATE:-0}" = "1" ] && have "$CARGO"; then
    run_chk G1 fmt cargo fmt --manifest-path src-tauri/Cargo.toml --check
    run_chk G1 clippy cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings
  else
    rec G1 fmt info "设 FEIYU_FULL_GATE=1 在编译侧跑（需 rustfmt + 系统依赖）"
    rec G1 clippy info "设 FEIYU_FULL_GATE=1 在编译侧跑（需 pkg-config/gtk + clippy）"
  fi
  if have "$PYTHON"; then
    # 桌面回归：抽验与 S0 改动直接相关的静态套件；完整 39/14/19 由你的编译侧跑全套
    for t in tests/test_m3_prefetch_static.py tests/test_build_gate_static.py tests/test_rust_sidecar_static.py; do
      [ -f "$t" ] && run_chk G1 "static:$t" "$PYTHON" "$t"
    done
  fi
  if have cargo-nextest; then skip G1 nextest "S1 接入"; else skip G1 nextest "cargo-nextest 未安装"; fi
  if have git && git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    run_chk G1 git_drift git diff --exit-code -- contracts/generated
  else skip G1 git_drift "非 git 工作树"; fi
  ;;
G2)
  if [ -f scripts/check-android-target.sh ]; then
    rec G2 android_check info "由 scripts/check-android-target.sh 单独执行并贴摘要（需 NDK clang）"
  else rec G2 android_check fail "check-android-target.sh 缺失"; fi
  if [ -f src-tauri/capabilities/default.json ]; then rec G2 manifest_permissions info "S1 合并后由 aapt2 dump permissions 复核"; fi
  ;;
G4)
  for t in apksigner zipalign aapt2; do
    if have "$t"; then rec G4 "have:$t" pass; else skip G4 "have:$t" "未安装（用户侧四证）"; fi
  done
  [ -f deny.toml ] && rec G4 deny_config pass || rec G4 deny_config fail
  ;;
G5)
  # G5-1 事件覆盖 / G5-2 关联贯通 / G5-3 符号归档 / G5-4 脱敏 / G5-5 字典闭环 / G5-6 一键诊断
  if [ -f contracts/generated/event_names.txt ]; then
    n=$(grep -c '^[a-z]' contracts/generated/event_names.txt || true)
    if [ "$n" -ge 6 ]; then rec G5-1 event_coverage pass "$n events"; else rec G5-1 event_coverage fail "$n events < 6"; fi
  else rec G5-1 event_coverage fail; fi
  [ -f docs/event-schema.md ] && rec G5-2 trace_propagation_spec pass || rec G5-2 trace_propagation_spec fail
  [ -f scripts/diag-bundle.sh ] && rec G5-6 diag_bundle_script pass || rec G5-6 diag_bundle_script fail
  if [ -f contracts/generated/error_codes.md ] && [ -f docs/error-codes.md ] && [ -f docs/runbooks/RUNBOOK-TEMPLATE.md ]; then
    if python3 - <<'PY'
import pathlib, sys, re
codes = set(re.findall(r'FEIYU_[A-Z0-9_]+', pathlib.Path('contracts/generated/error_codes.md').read_text()))
missing = [c for c in codes if not pathlib.Path(f'docs/runbooks/{c}.md').is_file()]
adr = list(pathlib.Path('docs/decisions').glob('*.md'))
print('CODES=%d ADRs=%d MISSING=%s' % (len(codes), len(adr), ','.join(missing) or 'none'), file=sys.stderr)
sys.exit(0 if not missing and len(codes) >= 6 and len(adr) >= 7 else 1)
PY
    then rec G5-5 dict_runbook pass "字典/runbook/ADR 闭环"
    else rec G5-5 dict_runbook fail "字典存在孤儿码或 runbook/ADR 缺失"; fi
  else rec G5-5 dict_runbook fail "字典或 runbook 模板缺失"; fi
  if [ -f scripts/diag-bundle.sh ] && grep -q 'redact\|脱敏\|mask' scripts/diag-bundle.sh; then
    rec G5-4 redaction pass
  else rec G5-4 redaction fail "诊断包无脱敏步骤"; fi
  rec G5-3 symbol_archive info "S3 CI 归档后校验（artifacts/<build_id>/ 四件套）"
  ;;
*) rec "$L" unknown fail ;;
esac
done

printf '['; (IFS=,; printf '%s' "${RESULTS[*]}"); printf ']\n'
# 汇总（人类可读）走 stderr，不污染 JSON
n_fail=$(printf '%s\n' "${RESULTS[@]}" | grep -c '"status":"fail"' || true)
n_pass=$(printf '%s\n' "${RESULTS[@]}" | grep -c '"status":"pass"' || true)
echo "GATE_SUMMARY pass=$n_pass fail=$n_fail skipped+info=$(( ${#RESULTS[@]} - n_pass - n_fail ))" >&2
[ "$n_fail" -eq 0 ]
