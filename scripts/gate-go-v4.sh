#!/usr/bin/env bash
# S2-GO/v4 独立门禁 G8（新文件名：不覆盖 G7 / 两棵树各自的 gate.sh）
# 定位：v4 **开工包**的形态守卫。接线由执行端在真机侧写（受控例外），
# 所以 wiring_present / wiring_no_writable_release 在未写时标 info 而非 fail，
# 不阻断开工；写完自动转 pass。真机 3 个证据位固定 info，skipped/info 不算 pass。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$ROOT"
declare -a R=()
rec() { R+=("{\"level\":\"G8\",\"id\":\"$1\",\"status\":\"$2\",\"detail\":$(python3 -c 'import json,sys;print(json.dumps(sys.argv[1]))' "${3:-}")}"); }

EV=scripts/collect-v4-evidence.sh
RB=docs/runbooks/FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED.md
WX=docs/runbooks/FEIYU_GO_WX_EXEC_BLOCKED.md
VP=docs/version-pins-go-v4.md
DOC=S2-GO-V4-DELIVERY.md
YML=.github/workflows/go-apk.yml

# 1 接线存在性（执行端受控例外的产物，未写不算失败）
mapfile -t W < <(grep -rl 'nativeLibraryDir' src-tauri/src 2>/dev/null | sort)
if [ "${#W[@]}" -gt 0 ]; then
  rec wiring_present pass "nativeLibraryDir 接线文件 ${#W[@]} 份：$(IFS=,; echo "${W[*]}")"
else
  rec wiring_present info "待执行端 v4 diff（ApplicationInfo.nativeLibraryDir 经 JNI/Context）"
fi

# 2 W^X 守卫：接线文件内不得出现自释放/可写目录 exec
if [ "${#W[@]}" -gt 0 ]; then
  if ! grep -qE 'getFilesDir|getCacheDir|ensure_at\(|std::fs::write|EMBEDDED_BYTES|Command::new\(.*(filesDir|cacheDir)' "${W[@]}"; then
    rec wiring_no_writable_release pass "接线只读 nativeLibraryDir，无自释放链"
  else rec wiring_no_writable_release fail "接线检出桌面自释放/可写目录 exec 字样"; fi
else
  rec wiring_no_writable_release info "待执行端 v4 diff 后检查（守卫条件已就绪）"
fi

# 3 取证脚本
if [ -f "$EV" ] && bash -n "$EV" \
   && grep -q 'EXECVE_REALITY' "$EV" && grep -q 'ls -l "\$LIBDIR' "$EV" \
   && grep -q 'mount' "$EV" && grep -q 'window-acceptance.md' "$EV" \
   && grep -q 'BLOCKED_ADB_MISSING' "$EV"; then
  rec evidence_script pass "adb 取证 + execve + 权限位 + noexec + 人工表模板，无 adb 时如实 BLOCKED"
else rec evidence_script fail "collect-v4-evidence.sh 缺项/语法错"; fi

# 4 runbook + 钉值 + 四件套
if [ -f "$RB" ] && [ -f "$VP" ] && [ -f "$DOC" ] \
   && grep -q '## Detect' "$RB" && grep -q '11 段' "$RB"; then
  rec docs_closure pass "v4 runbook(11 段+Detect) + 钉值表 + 四件套"
else rec docs_closure fail "v4 文档缺项"; fi

# 5 字典闭环路径（改 feiyu.toml → gen-contracts.sh → runbook → G5-5），不改契约真相本身
if [ -f "$DOC" ] && grep -q 'contracts/feiyu.toml' "$DOC" \
   && grep -q 'gen-contracts.sh' "$DOC" && grep -q 'G5-5' "$DOC" \
   && grep -q 'FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED' "$DOC"; then
  rec contract_flow_documented pass "错误码按字典 §3 流程收口，开工包不擅自改契约真相"
else rec contract_flow_documented fail "字典闭环流程未登记"; fi

# 6 v3.1 遗留的 step 名 G6 残留清理
if [ -f "$YML" ] && ! grep -q 'Gate G7.*G0/G1/G4/G5/G6' "$YML" \
   && grep -q 'gate.sh G0 G1 G4 G5 >' "$YML"; then
  rec ci_step_name_clean pass "step 名无 G6 残留，调用仍为 G0 G1 G4 G5"
else rec ci_step_name_clean fail "go-apk.yml step 名仍带 G6 或调用被改"; fi

# 7 修正 v3 runbook 的「本树无 contracts」错误口径
if [ -f "$WX" ] && ! grep -q '本树无 `contracts/feiyu.toml`' "$WX" \
   && grep -q 'contracts/feiyu.toml' "$WX"; then
  rec wx_runbook_corrected pass "Android 侧树确有契约真相，字典流程已指回 §3"
else rec wx_runbook_corrected fail "W^X runbook 仍含错误口径"; fi

# 8~10 只能真机给 → info，不伪装 pass
rec execve_reality info "adb shell <nativeLibraryDir>/libmusic-dl-sidecar.so --help 的真实输出归开窗验收"
rec seven_source_replay info "7 源 HTTP/业务码/条数/耗时表归开窗验收，产出端沙盒无联网不代跑"
rec window_acceptance info "6 条开窗盲区 + 子进程存活只能真机看/听/点"

printf '['; (IFS=,; printf '%s' "${R[*]}"); printf ']\n'
nf=$(printf '%s\n' "${R[@]}" | grep -c '"status":"fail"' || true)
np=$(printf '%s\n' "${R[@]}" | grep -c '"status":"pass"' || true)
echo "G8_SUMMARY pass=$np fail=$nf info=$(( ${#R[@]} - np - nf ))" >&2
[ "$nf" -eq 0 ]
