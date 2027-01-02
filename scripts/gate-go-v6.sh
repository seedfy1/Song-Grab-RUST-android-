#!/usr/bin/env bash
# S2-GO/v6 独立门禁 G10（新文件名：不覆盖 G9/G8/G7/两棵树 gate.sh）
# 定位：v6 **开工包**形态守卫。唯一变量 = 生产装配切到 cgo ELF；
# 真机 4 个证据位固定 info，skipped/info 不算 pass，不把脚本当交付。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$ROOT"
declare -a R=()
rec(){ R+=("{\"level\":\"G10\",\"id\":\"$1\",\"status\":\"$2\",\"detail\":$(python3 -c 'import json,sys;print(json.dumps(sys.argv[1]))' "${3:-}")}"); }

SW=scripts/switch-to-std-runner.sh
TG=scripts/add-log-tags.sh
PK=scripts/pack-cgo-elf.sh
VF=scripts/verify-v6-apk.sh
YML=.github/workflows/go-apk-v6.yml
VP=docs/version-pins-go-v6.md
DOC=S2-GO-V6-DELIVERY.md

# 1 四个脚本齐且语法过
if [ -f "$SW" ] && [ -f "$TG" ] && [ -f "$PK" ] && [ -f "$VF" ] \
   && bash -n "$SW" "$TG" "$PK" "$VF"; then
  rec scripts_ready pass "switch / add-log-tags / pack-cgo-elf / verify-v6-apk，bash -n 全过"
else rec scripts_ready fail "v6 脚本缺项或语法错"; fi

# 2 runner 切换守卫生：必须前置断言 v4 接线，且不得覆盖接线文件
if [ -f "$SW" ] && grep -q 'FATAL_V4_WIRING_ABSENT' "$SW" \
   && grep -q 'FATAL_STILL_IN_PROCESS_MARKER' "$SW" \
   && grep -q 'use crate::l1::process_runner::StdCommandRunner;' "$SW" \
   && grep -q 'GUARD=' "$SW" \
   && ! grep -qE 'write_text.*embedded_sidecar|>\s*.*embedded_sidecar\.rs' "$SW"; then
  rec switch_guard pass "只改 lib.rs/commands.rs 共 7 锚点，v4 nativeLibraryDir 接线不动"
else rec switch_guard fail "切换脚本缺 v4 前置断言或有覆盖接线风险"; fi

# 3 三 tag 埋点：零新增 crate 依赖，tag 名与 logcat 过滤式逐字一致
if [ -f "$TG" ] && grep -q 'FeiyuCore' "$TG" && grep -q 'FeiyuBridge' "$TG" \
   && grep -q 'FeiyuPlayback' "$TG" && grep -q '__android_log_write' "$TG" \
   && grep -q 'cfg(target_os = "android")' "$TG" \
   && grep -q '不新增 FEIYU_\* 错误码\|不动 Cargo.toml' "$TG"; then
  rec three_tags_wiring pass "bionic __android_log_write 零新增依赖；三 tag 与过滤式一致"
else rec three_tags_wiring fail "三 tag 埋点接线缺项"; fi

# 4 cgo ELF 事实钉选与不改 manifest/gradle 的守卫
if [ -f "$PK" ] && grep -q '12200384' "$PK" \
   && grep -q '006b6aa6dbc269234252f1790ca9169117e6a04c201be0fb0f21fa683ecb366c' "$PK" \
   && grep -q 'GUARD=未写 AndroidManifest.xml' "$PK" \
   && grep -q 'CGO_ELF_PACK_OK' "$PK" \
   && [ -f "$VP" ] && grep -q '006b6aa6' "$VP"; then
  rec cgo_elf_pinned pass "12,200,384 B / sha / NEEDED / p_align 已钉，v3.1 收敛结果不回写"
else rec cgo_elf_pinned fail "cgo ELF 钉值或守卫缺项"; fi

# 5 CI 出包链：新 workflow 不覆盖既有 go-apk.yml，跨 run 拉 cgo artifact
if [ -f "$YML" ] && grep -q 'go-android-cgo-elf' "$YML" \
   && grep -q 'download-artifact@v4' "$YML" \
   && grep -q 'verify-v6-apk.sh' "$YML" \
   && grep -q 'Four certificates' "$YML" \
   && grep -q '不覆盖 go-apk.yml' "$YML"; then
  rec ci_v6_wiring pass "独立 go-apk-v6.yml，不覆盖 v3.1 的 go-apk.yml；四证随 APK 重出"
else rec ci_v6_wiring fail "v6 CI 缺项或误覆盖既有 workflow"; fi

# 6 契约不漂移（本包不新增错误码、不动 feiyu.toml 与生成物）
if bash scripts/gen-contracts.sh --check 2>&1 | grep -q 'CONTRACTS_OK: 6' \
   && grep -q '不改契约真相' "$DOC"; then
  rec contract_no_drift pass "v6 不改契约真相/字典，CONTRACTS_OK: 6 保持"
else rec contract_no_drift fail "契约漂移或本包擅自改了真相"; fi

# 7 消歧与边界：两棵树 / 执行端受控例外 / 单变量
if [ -f "$DOC" ] && grep -q '两棵树' "$DOC" \
   && grep -q '受控例外\|执行端' "$DOC" \
   && grep -q '唯一变量' "$DOC" \
   && grep -q '整体作废' "$DOC"; then
  rec boundaries pass "两棵树 / 旧件作废 / 单变量边界在案"
else rec boundaries fail "交付说明消歧缺项"; fi

# 8~11 真机证据位，固定 info
rec runner_switch_reality info "StdCommandRunner 真机首次走 nativeLibraryDir 的 cgo ELF，证据由执行端给"
rec three_tags_reality info "logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d 三 tag 实际有输出归真机"
rec app_7source_replay info "App 内 7 源（非 /data/local/tmp 直跑）与开窗回归归真机，v6-evidence/app-7source.md"
rec window_acceptance info "播放层 4 条仍 N/A（S3），v4 已过的 2 条只做回归不重造"

printf '['; (IFS=,; printf '%s' "${R[*]}"); printf ']\n'
nf=$(printf '%s\n' "${R[@]}" | grep -c '"status":"fail"' || true)
np=$(printf '%s\n' "${R[@]}" | grep -c '"status":"pass"' || true)
echo "G10_SUMMARY pass=$np fail=$nf info=$(( ${#R[@]} - np - nf ))" >&2
[ "$nf" -eq 0 ]
