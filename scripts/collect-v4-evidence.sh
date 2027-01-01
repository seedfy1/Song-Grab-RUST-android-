#!/usr/bin/env bash
# S2-GO/v4 · 真机开窗验收取证固化（唯一变量 = StdCommandRunner nativeLibraryDir 接线）
# 用法：bash scripts/collect-v4-evidence.sh <apk> [out_dir]
# 无 adb / 设备未连时如实输出 BLOCKED_* 并以非 0 退出，绝不伪造 execve 结论。
set -uo pipefail
APK="${1:-}"
OUT="${2:-v4-evidence}"
LOG="$OUT/evidence.log"
mkdir -p "$OUT"
: > "$LOG"

say() { echo "$*" | tee -a "$LOG"; }
say "V4_EVIDENCE_BEGIN"
say "APK=${APK:-<unset>}"
say "HOST=$(uname -srm 2>/dev/null || true)"

if ! command -v adb >/dev/null 2>&1; then
  say "BLOCKED_ADB_MISSING=1"
  say "HINT=手机本机可用 Termux android-tools 的 adb、Shizuku 起服务、或 Android 11+ 无线调试 adb pair/connect；有 adb 通道后 APK 由主机 adb install -r 推送，不必先把 71MB 拉进手机"
  say "EVIDENCE_SUMMARY=blocked_no_adb"
  exit 2
fi
say "ADB_VERSION=$(adb version 2>&1 | head -1)"
if ! adb get-state >/dev/null 2>&1; then
  say "BLOCKED_NO_DEVICE=1"
  say "EVIDENCE_SUMMARY=blocked_no_device"
  exit 2
fi
say "ADB_STATE=$(adb get-state 2>&1)"

if [ -z "$APK" ] || [ ! -f "$APK" ]; then
  say "APK_MISSING_OR_NOT_LOCAL=1"
  say "NOTE=APK 可在主机侧，用 adb install -r <主机路径> 推送；本脚本不强求 APK 落在手机"
else
  say "APK_SIZE=$(stat -c %s "$APK")"
  say "APK_SHA256=$(sha256sum "$APK" | cut -d' ' -f1)"
  adb install -r "$APK" > "$OUT/adb-install.txt" 2>&1 || { say "ADB_INSTALL_FAILED"; cat "$OUT/adb-install.txt" | tee -a "$LOG"; }
  say "ADB_INSTALL_EXIT=$?"
fi

PKG="${FEIYU_PKG:-com.songgrab.app}"
say "PKG=$PKG"
adb shell pm path "$PKG" > "$OUT/pm-path.txt" 2>&1 || true
say "PM_PATH=$(tr '\n' ' ' < "$OUT/pm-path.txt")"

# nativeLibraryDir 定位：不写死 /data/app 通配符展开（手机 shell 可能无 glob），用 pm path 反推
BASE="$(adb shell pm path "$PKG" 2>/dev/null | head -1 | sed 's|^package:||; s|/base.apk$||' | tr -d '\r')"
say "APP_BASE=$BASE"
LIBDIR="${BASE}/lib/arm64"
say "NATIVE_LIB_DIR=$LIBDIR"

adb shell ls -l "$LIBDIR/libmusic-dl-sidecar.so" > "$OUT/ls-native-lib.txt" 2>&1 || true
say "--- ls -l (权限位 / 属主) ---"; cat "$OUT/ls-native-lib.txt" | tee -a "$LOG"
adb shell mount > "$OUT/mount.txt" 2>&1 || true
say "--- mount noexec 相关 ---"; grep -E ' /data |noexec' "$OUT/mount.txt" | tee -a "$LOG" || say "NO_NOEXEC_LINE"

# 唯一硬证据：直接 execve。
# v5 收口修正：本 Go CLI 要求 command 是第一个参数，--help 被当成命令、退 2 但输出真实 JSON 信封；
# v4 用「--help 退 0」判据会误报 FAIL（工单 §7.1）。改用 `sources`（无参数、exit 0、输出 "ok":true）。
adb shell "$LIBDIR/libmusic-dl-sidecar.so" --help > "$OUT/execve-help.txt" 2>&1
HELP_EX=$?
say "EXECVE_HELP_EXIT=$HELP_EX（仅留档，不作判据）"
say "--- execve --help 输出（前 20 行） ---"
head -20 "$OUT/execve-help.txt" | tee -a "$LOG"
adb shell "$LIBDIR/libmusic-dl-sidecar.so" sources > "$OUT/execve-sources.txt" 2>&1
EX=$?
say "EXECVE_EXIT=$EX"
say "--- execve sources 输出（前 20 行） ---"
head -20 "$OUT/execve-sources.txt" | tee -a "$LOG"
if [ "$EX" -eq 0 ] && grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$OUT/execve-sources.txt" \
   && ! grep -qiE 'Permission denied|EACCES|not executable' "$OUT/execve-sources.txt"; then
  say "EXECVE_REALITY=PASS（sources 退 0 且输出 ok:true，v4 真机实测已证）"
else
  say "EXECVE_REALITY=FAIL（按 W^X runbook §9 单列一轮查 PT_INTERP / ET_DYN 加载差异，不猜改业务代码）"
fi

adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d > "$OUT/logcat-tags.txt" 2>&1 || true
adb logcat -b main -b system -b crash -d -v threadtime > "$OUT/logcat-full.txt" 2>&1 || true
say "LOGCAT_TAG_LINES=$(wc -l < "$OUT/logcat-tags.txt")"
say "LOGCAT_FULL_LINES=$(wc -l < "$OUT/logcat-full.txt")"

# 人工填的模板，脚本不代填、不伪造
cat > "$OUT/window-acceptance.md" <<'TPL'
# v4 开窗验收（人工逐条填 过/不过 + 状态文字，不填视为未完成）

| # | 条目 | 结果 | 证据/状态文字 |
|---|---|---|---|
| 1 | 熄屏 >=600000ms 不断音 | 待填 | |
| 2 | 通知/锁屏控件 | 待填 | |
| 3 | 切应用返回 | 待填 | |
| 4 | 厂商 ROM 省电不杀前台服务/子进程 | 待填 | |
| 5 | 通知点击恢复 | 待填 | |
| 6 | 旋转/字体缩放重建不白屏 | 待填 | |

## 7 源联网复验（逐源填 HTTP 状态 / 业务 code / 条数 / 耗时）
| 源 | HTTP | 业务 code | 条数 | 耗时 | 备注 |
|---|---|---|---|---|---|
| bilibili | | | | | |
| joox | | | | | |
| kugou | | | | | 酷狗 mobilecdn IPv6 无响应为观察项，如实写 |
| kuwo | | | | | |
| migu | | | | | |
| netease | | | | | |
| qq | | | | | |
TPL
say "TEMPLATES=window-acceptance.md（6 条盲区 + 7 源表）"
say "EVIDENCE_SUMMARY=collected（execve 结论见 EXECVE_REALITY；人工表待填）"
