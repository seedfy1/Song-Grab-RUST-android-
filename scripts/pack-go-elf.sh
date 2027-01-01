#!/usr/bin/env bash
# S2-GO/v3 · 唯一变量：把 v2 产出的 Go ELF 以「可被 exec 的 native lib」形态放进 Android 工程。
#
# 覆盖目标：Android 侧树根（S1/v5 那棵树，含 src-tauri/gen/android）。
# 输入 ELF 由 Go 独立根 / S2-GO-v2-artifacts 提供，不在本包内（产出端无该 12MB 产物）。
#
# 事实口径（S2-GO/v2 执行端回交 §5 / elf-facts.txt）：
#   libmusic-dl-sidecar.so 12,154,938 B / sha256 fff9c41e…089a78
#   ELF64 / ET_DYN(PIE) / Machine AArch64 / PT_INTERP=/system/bin/linker64 / NEEDED=0
#   4 个 LOAD 的 p_align 全 0x10000(64KB) ≥16KB
#
# W^X：Android 10+ 禁止从应用可写目录 exec。
# 本脚本只把 .so 放进 gen/android 的 jniLibs，由包管理器解到只读可执行的
# nativeLibraryDir；绝不复制/释放到应用可写目录。extractNativeLibs=true 是必需项
# （否则 .so 从 base.apk 直接映射，没有可 execve 的文件路径）。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GEN="$ROOT/src-tauri/gen/android"
ELF="${FEIYU_GO_ELF:-}"
LOG="${FEIYU_PACK_LOG:-$ROOT/go-elf-pack.log}"

{
echo "PACK_ROOT=$ROOT"
echo "GEN=$GEN"
echo "FEIYU_GO_ELF=${ELF:-<unset>}"
} > "$LOG"

if [ -z "$ELF" ] || [ ! -f "$ELF" ]; then
  echo "FATAL: FEIYU_GO_ELF 未指向 v2 产出的 libmusic-dl-sidecar.so" | tee -a "$LOG"
  echo "HINT: FEIYU_GO_ELF=/path/to/S2-GO-v2-artifacts/libmusic-dl-sidecar.so bash scripts/pack-go-elf.sh" | tee -a "$LOG"
  exit 2
fi
test -d "$GEN" || { echo "FATAL: $GEN 不存在（先跑 tauri android init）" | tee -a "$LOG"; exit 2; }

# --- ELF 形态校验（不硬断言 p_align，只核魔数/体积/机型；p_align 事实已由 build.log 给出） ---
MAGIC="$(head -c 4 "$ELF" | od -An -tx1 | tr -d ' \n')"
SIZE="$(stat -c %s "$ELF")"
echo "ELF_MAGIC=$MAGIC" | tee -a "$LOG"
echo "ELF_SIZE=$SIZE" | tee -a "$LOG"
[ "$MAGIC" = "7f454c46" ] || { echo "FATAL: 输入不是 ELF" | tee -a "$LOG"; exit 2; }
[ "$SIZE" -gt 0 ] || { echo "FATAL: 输入为空" | tee -a "$LOG"; exit 2; }
if command -v readelf >/dev/null 2>&1; then
  readelf -h "$ELF" | grep -E 'Class:|Type:|Machine:' | tee -a "$LOG"
  echo "--- LOAD p_align (v2 事实：4×0x10000) ---" | tee -a "$LOG"
  readelf -lW "$ELF" | grep LOAD | tee -a "$LOG"
fi

# --- 定位模块（不写死 app/，沿用 S1/v2 的 find 兜底） ---
SRC_DIR="$(find "$GEN" -type d -path '*/src/main' | head -1)"
if [ -z "$SRC_DIR" ]; then
  echo "FATAL: 找不到 gen/android 下的 src/main" | tee -a "$LOG"; exit 2
fi
echo "ANDROID_MODULE_SRC=$SRC_DIR" | tee -a "$LOG"

JNI="$SRC_DIR/jniLibs/arm64-v8a"
mkdir -p "$JNI"
cp -f "$ELF" "$JNI/libmusic-dl-sidecar.so"
chmod 0644 "$JNI/libmusic-dl-sidecar.so"   # 包管理器解包时决定最终权限；源码树内不需要可执行位
echo "JNI_DEST=$JNI/libmusic-dl-sidecar.so" | tee -a "$LOG"
echo "JNI_DEST_SIZE=$(stat -c %s "$JNI/libmusic-dl-sidecar.so")" | tee -a "$LOG"

# --- AndroidManifest.xml：幂等加 android:extractNativeLibs="true" ---
MANIFEST="$SRC_DIR/AndroidManifest.xml"
if [ -f "$MANIFEST" ]; then
  python3 - "$MANIFEST" <<'PYEOF' | tee -a "$LOG"
import re,sys
p=sys.argv[1]; s=open(p,encoding='utf-8').read(); orig=s
if 'android:extractNativeLibs' in s:
    s=re.sub(r'android:extractNativeLibs\s*=\s*"[^"]*"','android:extractNativeLibs="true"',s,count=1)
else:
    s=re.sub(r'(<application\b)',r'\1 android:extractNativeLibs="true"',s,count=1)
if s!=orig: open(p,'w',encoding='utf-8').write(s); print('MANIFEST_PATCHED=extractNativeLibs=true')
else: print('MANIFEST_ALREADY_OK=extractNativeLibs=true')
PYEOF
else
  echo "MANIFEST_MISSING: 需执行端在 gen/android 侧确认 <application> 的 extractNativeLibs" | tee -a "$LOG"
fi

# --- 静态自证：脚本本身不含任何「往可写目录释放再 exec」的接线 ---
echo "W_X_CONTRACT=jniLibs only; no writable-dir self-release; no exec from app-writable paths" | tee -a "$LOG"
echo "PRODUCT_SHAPE=lib/arm64-v8a/libmusic-dl-sidecar.so" | tee -a "$LOG"
echo "PACK_SUMMARY_OK" | tee -a "$LOG"
