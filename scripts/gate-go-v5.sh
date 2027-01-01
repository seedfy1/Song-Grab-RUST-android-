#!/usr/bin/env bash
# S2-GO/v5 独立门禁 G9（新文件名：不覆盖 G8 / G7 / 两棵树 gate.sh）
# 定位：v5 收口包的形态守卫 + 把 v4 真机 execve 证据固化成一个 pass 项。
# 唯一变量 = Go ELF 的 Android DNS 口径；其真机判据仍固定 info，不伪装 pass。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$ROOT"
declare -a R=()
rec() { R+=("{\"level\":\"G9\",\"id\":\"$1\",\"status\":\"$2\",\"detail\":$(python3 -c 'import json,sys;print(json.dumps(sys.argv[1]))' "${3:-}")}"); }

EV=scripts/collect-v4-evidence.sh
RB=docs/runbooks/FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF.md
RB2=docs/runbooks/FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED.md
VP=docs/version-pins-go-v5.md
DOC=S2-GO-V5-DELIVERY.md
PATCH=patches/go-base/scripts/build-go-android-cgo.sh
CYML=patches/go-base/.github/workflows/go-cgo-rebuild.yml

# 1 契约闭环（字典 §3）：真相 + 生成物 + 两 runbook + G5-5 复核
if [ -f contracts/feiyu.toml ] && [ -f contracts/generated/error_codes.md ] \
   && grep -q 'FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED' contracts/feiyu.toml \
   && grep -q 'FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF' contracts/feiyu.toml \
   && grep -q 'FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED' docs/error-codes.md \
   && grep -q 'FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF' docs/error-codes.md \
   && [ -f "$RB" ] && [ -f "$RB2" ] \
   && bash scripts/gen-contracts.sh --check 2>&1 | grep -q 'CONTRACTS_OK: 6'; then
  rec contract_closure pass "2 错误码按字典 §3 登记，6 生成物无漂移，runbook 齐"
else rec contract_closure fail "契约/字典/runbook/生成物闭环缺项"; fi

# 2 DNS 口径：runbook 记明根因与修复路径，不硬编码伪造结论
if [ -f "$RB" ] && grep -q '/etc/resolv.conf' "$RB" \
   && grep -q 'CGO_ENABLED=1' "$RB" && grep -q 'getaddrinfo' "$RB" \
   && grep -q '## Detect' "$RB" && grep -q '11 段' "$RB"; then
  rec dns_root_cause_pinned pass "纯 Go 解析器无 resolv.conf → cgo/bionic getaddrinfo 口径已钉"
else rec dns_root_cause_pinned fail "DNS runbook 缺根因/修复/Detect 段"; fi

# 3 cgo 重编接线（Go 独立根可选补丁，不跨树覆盖）
if [ -f "$PATCH" ] && bash -n "$PATCH" \
   && grep -q 'CGO_ENABLED=1' "$PATCH" \
   && grep -q 'aarch64-linux-android24-clang' "$PATCH" \
   && grep -q 'GOPROXY=off' "$PATCH" \
   && grep -q 'CGO_BUILD_OK' "$PATCH" \
   && [ -f "$CYML" ] && grep -q 'go-android-cgo-elf' "$CYML"; then
  rec cgo_rebuild_wiring pass "NDK clang 重编脚本 + CI artifact 齐（CI 不宣称 DNS 可用）"
else rec cgo_rebuild_wiring fail "cgo 重编接线缺项/语法错"; fi

# 4 判据修正（v4 工单 §7.1/§7.5 的误报）
if [ -f "$EV" ] && bash -n "$EV" \
   && grep -q 'execve-sources.txt' "$EV" \
   && grep -q '"ok"\[\[:space:\]\]\*' "$EV" \
   && grep -q 'EXECVE_HELP_EXIT=.*仅留档' "$EV" \
   && ! grep -q 'say "EXECVE_EXIT=\$EX".*--help' "$EV"; then
  rec execve_criterion_fixed pass "EXECVE_REALITY 改 sources 退0+ok:true；--help 仅留档"
else rec execve_criterion_fixed fail "collect 脚本判据仍以 --help 退 0 为准"; fi

# 5 把 v4 真机 execve 证据固化为 pass（依据：工单 §7.1 ls -l 755 / /data 无 noexec / sources ok:true）
if [ -f "$VP" ] && grep -q 'EXECVE_REALITY=PASS' "$VP" \
   && grep -q 'rwxr-xr-x' "$VP" && grep -q '无 noexec' "$VP"; then
  rec execve_reality_pinned pass "v4 真机硬证据已钉入 version-pins-go-v5.md，G8 info 位有出处"
else rec execve_reality_pinned fail "execve 证据未固化"; fi

# 6 两棵树消歧 + 旧件不复活
if [ -f "$DOC" ] && grep -q '两棵树' "$DOC" \
   && grep -q 'patches/go-base' "$DOC" \
   && grep -q 'v6' "$DOC" \
   && grep -q '整体作废' "$DOC" \
   && [ ! -f EXEC-AGENT-PROMPT-S2.md ]; then
  rec ambiguity_table pass "两棵树 / 补丁归属 / v6 边界在案，旧五源提示词不复活"
else rec ambiguity_table fail "消歧表缺项"; fi

# 7 真机判据位（唯一变量的验收，只能执行端给）
rec seven_source_replay info "cgo ELF 真机 7 源 ok:true + HTTP/业务码/条数/耗时表，产出端沙盒无联网不代跑"
# 8 生产装配切换留 v6，不伪装本轮完成
rec runner_switch_deferred info "InProcessRunner→StdCommandRunner 与三 tag 埋点留 v6，不混进 v5 单变量"
# 9 开窗 6 条中 4 条因无播放层 N/A，S3 才补
rec window_acceptance_deferred info "4 条播放层盲区 N/A（S3 才做），v4 已过的 2 条不重跑"

printf '['; (IFS=,; printf '%s' "${R[*]}"); printf ']\n'
nf=$(printf '%s\n' "${R[@]}" | grep -c '"status":"fail"' || true)
np=$(printf '%s\n' "${R[@]}" | grep -c '"status":"pass"' || true)
echo "G9_SUMMARY pass=$np fail=$nf info=$(( ${#R[@]} - np - nf ))" >&2
[ "$nf" -eq 0 ]
