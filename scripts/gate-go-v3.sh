#!/usr/bin/env bash
# S2-GO/v3.1 独立门禁 G7（新文件名，不覆盖任何既有 gate.sh）
# v3.1：pack_wiring 改查 useLegacyPackaging；four_certs 增 check_elf_alignment.sh 落盘守卫；
#       ci_deps 增 4 targets / gate 层名防回退。项数不变（7 pass + 2 info）。
# 两棵树各有一份 gate.sh：Go 独立根的（G0/G1/G4/G5/G6）与 Android 侧树的（契约口径）。
# 本脚本谁都不覆盖，只验 v3 的「ELF 进包形态 + W^X 接线 + CI 可运行性」这一变量。
# 输出结构化 JSON 摘要，工单贴摘要；skipped/info 不算 pass。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
declare -a R=()
rec() { R+=("{\"level\":\"G7\",\"id\":\"$1\",\"status\":\"$2\",\"detail\":$(python3 -c 'import json,sys;print(json.dumps(sys.argv[1]))' "${3:-}")}"); }

PACK=scripts/pack-go-elf.sh
DOC=S2-GO-V3-DELIVERY.md
YML=.github/workflows/go-apk.yml
ADR=docs/decisions/ADR-0009.md
RB=docs/runbooks/FEIYU_GO_WX_EXEC_BLOCKED.md
VP=docs/version-pins-go-v3.md

# 1 进包接线
if [ -f "$PACK" ] && bash -n "$PACK" \
   && grep -q 'jniLibs/arm64-v8a' "$PACK" \
   && grep -q 'libmusic-dl-sidecar.so' "$PACK" \
   && grep -q 'useLegacyPackaging = true' "$PACK" \
   && grep -q 'MANIFEST_ATTR_REMOVED' "$PACK" \
   && grep -q 'LEGACY_PACKAGING_SUMMARY' "$PACK" \
   && grep -q 'FEIYU_GO_ELF' "$PACK" \
   && grep -q 'PACK_SUMMARY_OK' "$PACK" \
   && ! grep -q 'exec-legacy-packaging' "$PACK"; then
  rec pack_wiring pass "FEIYU_GO_ELF → jniLibs + useLegacyPackaging=true（AGP 官方等价写法）"
else rec pack_wiring fail "pack-go-elf.sh 未收敛到 useLegacyPackaging / 仍留两份接线"; fi

# 2 W^X：脚本内不得出现「往应用可写目录释放再 exec」的字符串
if [ -f "$PACK" ] && ! grep -qE 'getFilesDir|getCacheDir|ensure_at\(|std::fs::write|Command::new' "$PACK"; then
  rec wx_no_writable_release pass "仅 jniLibs，无自释放/可写目录 exec"
else rec wx_no_writable_release fail "检出可写目录释放字样（注释中的否定表述请改写措辞）"; fi

# 3 ELF 事实口径写进代码（不硬编码伪造结论）
if [ -f "$PACK" ] && [ -f "$VP" ] \
   && grep -q 'fff9c41e' "$VP" && grep -q '12154938' "$VP" \
   && grep -q '0x10000' "$VP" && grep -q 'linker64' "$VP"; then
  rec elf_facts_pinned pass "12,154,938 B / sha / PIE+PT_INTERP / p_align 0x10000 已钉"
else rec elf_facts_pinned fail "ELF 事实未进 version-pins-go-v3.md"; fi

# 4 §7-1：CI 依赖安装（干净 runner 会红的那条）
if [ -f "$YML" ] && grep -q 'jsdom@26' "$YML" && grep -q 'pillow' "$YML" \
   && grep -q 'setup-go@v5' "$YML" && grep -q '1.25.1' "$YML" \
   && grep -q 'aarch64-linux-android,armv7-linux-androideabi,i686-linux-android,x86_64-linux-android' "$YML" \
   && grep -q 'gate.sh G0 G1 G4 G5 >' "$YML" \
   && ! grep -q 'gate.sh G0 G1 G4 G5 G6' "$YML"; then
  rec ci_deps pass "jsdom@26 + pillow + Go 1.25.1 + 4 targets + 无 G6（执行端 3 改动已收编）"
else rec ci_deps fail "go-apk.yml 缺依赖安装 / 4 targets / 仍带 G6"; fi

# 5 四证 + 16KB 打包侧
if [ -f "$YML" ] && grep -q 'apksigner' "$YML" && grep -q 'aapt2' "$YML" \
   && grep -q 'zipalign -c -P 16' "$YML" && grep -q 'check_elf_alignment' "$YML" \
   && grep -q 'pack-go-elf.sh' "$YML" \
   && [ -f scripts/check_elf_alignment.sh ] && bash -n scripts/check_elf_alignment.sh; then
  rec four_certs pass "四证 + zipalign -c -P 16 + check_elf_alignment.sh 已落盘"
else rec four_certs fail "出包验证据缺项 / check_elf_alignment.sh 未落盘"; fi

# 6 文档闭环
if [ -f "$ADR" ] && [ -f "$RB" ] && [ -f "$DOC" ] && [ -f "$VP" ]; then
  rec docs_closure pass "ADR-0009 / W^X runbook / 四件套 / v3 钉值表"
else rec docs_closure fail "文档缺项"; fi

# 7 消歧表（两棵树 / 包 sha / 旧件作废）
if [ -f "$DOC" ] && grep -q '两棵树' "$DOC" && grep -q '13885160' "$DOC" \
   && grep -q 'df92ccf9' "$DOC" && grep -q 'EXEC-AGENT-PROMPT-S2.md' "$DOC"; then
  rec ambiguity_table pass "包差异裁决 + 两棵树 + 旧件作废 均在案"
else rec ambiguity_table fail "消歧表缺项"; fi

# 8/9 只能由执行端真机/出包给证据 → info，不伪装 pass
rec elf_exec_reality info "execve nativeLibraryDir 的 .so：由 v3 开窗验收 adb shell ls -l + mount|grep noexec 给证据"
rec seven_source_replay info "7 源联网复验（HTTP/业务码/条数/耗时）属 v3 开窗验收，产出端沙盒无联网不代跑"

printf '['; (IFS=,; printf '%s' "${R[*]}"); printf ']\n'
nf=$(printf '%s\n' "${R[@]}" | grep -c '"status":"fail"' || true)
np=$(printf '%s\n' "${R[@]}" | grep -c '"status":"pass"' || true)
echo "G7_SUMMARY pass=$np fail=$nf info=$(( ${#R[@]} - np - nf ))" >&2
[ "$nf" -eq 0 ]
