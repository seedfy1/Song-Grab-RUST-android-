#!/usr/bin/env bash
# S2-GO/v6 · APK 重出后的四证 + 三 tag + 7 源取证（只读，不改包）
# 用法：bash scripts/verify-v6-apk.sh <apk> [out_dir]
# 真机 App 内 7 源由人工/前端触发，本脚本只固化 logcat 与信封证据，不伪造结果。
set -uo pipefail
APK="${1:-}"; OUT="${2:-v6-evidence}"; LOG="$OUT/verify.log"; mkdir -p "$OUT"; : > "$LOG"
say(){ echo "$*" | tee -a "$LOG"; }
say "V6_VERIFY_BEGIN"
[ -n "$APK" ] && [ -f "$APK" ] || { say "FATAL_APK_MISSING"; say "V6_VERIFY_EXIT=2"; exit 2; }
BT="${ANDROID_HOME:-/usr/local/lib/android/sdk}/build-tools/${SDK_BUILD_TOOLS:-36.0.0}"

say "APK_SIZE=$(stat -c %s "$APK")"
say "APK_SHA256=$(sha256sum "$APK" | cut -d' ' -f1)"
echo "--- apksigner verify ---" | tee -a "$LOG"
"$BT/apksigner" verify --print-certs "$APK" 2>&1 | tee -a "$LOG"
echo "--- aapt2 dump permissions ---" | tee -a "$LOG"
"$BT/aapt2" dump permissions "$APK" 2>&1 | tee -a "$LOG"
echo "--- zipalign -c -P 16 ---" | tee -a "$LOG"
"$BT/zipalign" -c -P 16 -v 4 "$APK" 2>&1 | tee -a "$LOG"
echo "--- check_elf_alignment.sh ---" | tee -a "$LOG"
if [ -f scripts/check_elf_alignment.sh ]; then bash scripts/check_elf_alignment.sh "$APK" 2>&1 | tee -a "$LOG";
else say "CHECK_ELF_ALIGNMENT_MISSING（应已在 v3.1 包内）"; fi
echo "--- merged manifest extractNativeLibs ---" | tee -a "$LOG"
"$BT/aapt2" dump xmltree "$APK" --file AndroidManifest.xml 2>/dev/null \
  | grep -i extractNativeLibs | tee -a "$LOG" || say "EXTRACT_NATIVE_LIBS_ATTR_ABSENT"
echo "--- zip entry for cgo ELF ---" | tee -a "$LOG"
unzip -lv "$APK" | grep 'lib/arm64-v8a/libmusic-dl-sidecar.so' | tee -a "$LOG"
if unzip -p "$APK" lib/arm64-v8a/libmusic-dl-sidecar.so > "$OUT/packed-elf.so" 2>/dev/null; then
  say "PACKED_ELF_SIZE=$(stat -c %s "$OUT/packed-elf.so")"
  say "PACKED_ELF_SHA256=$(sha256sum "$OUT/packed-elf.so" | cut -d' ' -f1)"
  [ "$(sha256sum "$OUT/packed-elf.so" | cut -d' ' -f1)" = "006b6aa6dbc269234252f1790ca9169117e6a04c201be0fb0f21fa683ecb366c" ] \
    && say "CGO_ELF_IN_APK=PASS（v5 cgo 版 sha 对上）" || say "CGO_ELF_IN_APK=FAIL 或为其它版本（如实）"
else say "PACKED_ELF_EXTRACT_FAILED"; fi

if command -v adb >/dev/null 2>&1 && adb get-state >/dev/null 2>&1; then
  adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d > "$OUT/logcat-tags.txt" 2>&1 || true
  adb logcat -b main -b system -b crash -d -v threadtime > "$OUT/logcat-full.txt" 2>&1 || true
  for t in FeiyuCore FeiyuBridge FeiyuPlayback; do
    n=$(grep -c "$t" "$OUT/logcat-tags.txt" 2>/dev/null || true)
    say "TAG_${t}_LINES=${n:-0}"
  done
  if grep -q 'FeiyuCore' "$OUT/logcat-tags.txt" && grep -q 'FeiyuBridge' "$OUT/logcat-tags.txt" \
     && grep -q 'FeiyuPlayback' "$OUT/logcat-tags.txt"; then
    say "G5_6_THREE_TAGS=PASS（三 tag 实际有输出）"
  else say "G5_6_THREE_TAGS=FAIL（三 tag 未齐，留单列一轮查 log_init 接线 / -llog）"; fi
else
  say "BLOCKED_ADB=1（三 tag 与 App 内 7 源只能真机给，info 不算 pass）"
fi

cat > "$OUT/app-7source.md" <<'TPL'
# v6 App 内 7 源复验（人工触发前端试搜后填，不填视为未完成）

判据：App 内「试搜」走 StdCommandRunner → nativeLibraryDir 的 cgo ELF；
与 v5 直接跑 /data/local/tmp ELF 的区别要在备注里写清（生产路径首次打通）。

| 源 | 结果条数 | 业务 code | 耗时 | 备注 |
|---|---|---|---|---|
| bilibili | | | | |
| joox | | | | |
| kugou | | | | 酷狗 mobilecdn IPv6 观察项 |
| kuwo | | | | |
| migu | | | | |
| netease | | | | |
| qq | | | | |

## 开窗回归（v4 已过的 2 条）
| 条目 | 结果 | 证据 |
|---|---|---|
| 切应用返回 | | |
| 旋转/字体缩放重建 | | |

## 播放层 4 条
仍 N/A（S3 才做），如实标注，不伪造。
TPL
say "TEMPLATE=app-7source.md（App 内 7 源 + 开窗回归 + 播放层 N/A）"
say "V6_VERIFY_DONE（结论以各 PASS/FAIL 行为准，脚本不宣称全绿）"
