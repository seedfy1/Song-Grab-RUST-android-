#!/usr/bin/env bash
# S2-GO/v3.1 · 收编 v3 回执 §8 AGP 结论：
#   把 v3 的「manifest 显式 android:extractNativeLibs="true"」换成 AGP 官方等价写法
#   android { packaging { jniLibs { useLegacyPackaging = true } } }。
#   执行端 v3 轮次的兜底脚本已合并进本脚本，不再留两份接线。
#
# 覆盖目标：Android 侧树根（含 src-tauri/gen/android）。
# 输入 ELF 由 v2 产物提供，不在本包内（产出端无该 .so）。
#
# 事实口径（工单-S2-GO-v2-执行端回交.md §5 / elf-facts.txt）：
#   libmusic-dl-sidecar.so 12,154,938 B / sha256 fff9c41e…089a78
#   ELF64 / ET_DYN(PIE) / AArch64 / INTERP=/system/bin/linker64 / NEEDED=0
#   4 个 LOAD 的 p_align 全 0x10000(64KB)
#
# W^X：Android 10+ 禁止从应用可写目录 exec。本脚本只把 .so 放进 jniLibs，
# 由包管理器解到只读可执行的 nativeLibraryDir；useLegacyPackaging=true 是必需项
# （否则 .so 从 base.apk 直接映射，拿不到可 execve 的文件路径）。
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

# --- ELF 形态校验（不硬断言 p_align，只核魔数/体积/机型） ---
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
chmod 0644 "$JNI/libmusic-dl-sidecar.so"   # 包管理器解包时决定最终权限
echo "JNI_DEST=$JNI/libmusic-dl-sidecar.so" | tee -a "$LOG"
echo "JNI_DEST_SIZE=$(stat -c %s "$JNI/libmusic-dl-sidecar.so")" | tee -a "$LOG"

# --- v3.1 收敛 1/2：删除 manifest 的显式属性（收敛旧状态，幂等） ---
# AGP 原句（run 53109265021）：
#   "android:extractNativeLibs is set to \"true\" in AndroidManifest.xml.
#    Avoid setting ... explicitly ..., and instead set
#    android.packagingOptions.jniLibs.useLegacyPackaging to true in the build script."
MANIFEST="$SRC_DIR/AndroidManifest.xml"
if [ -f "$MANIFEST" ]; then
  python3 - "$MANIFEST" <<'PYEOF' | tee -a "$LOG"
import re,sys
p=sys.argv[1]; s=open(p,encoding='utf-8').read(); orig=s
s=re.sub(r'\s*android:extractNativeLibs\s*=\s*"[^"]*"','',s,count=1)
if s!=orig:
    open(p,'w',encoding='utf-8').write(s)
    print('MANIFEST_ATTR_REMOVED=android:extractNativeLibs')
else:
    print('MANIFEST_ATTR_ALREADY_ABSENT=android:extractNativeLibs')
PYEOF
else
  echo "MANIFEST_MISSING: 由 AGP 从 useLegacyPackaging 注入 merged manifest" | tee -a "$LOG"
fi

# --- v3.1 收敛 2/2：构建脚本里设 useLegacyPackaging（AGP 官方等价写法） ---
mapfile -t GRADLES < <(find "$GEN" -maxdepth 2 -name build.gradle.kts -type f | sort)
echo "GRADLE_CANDIDATES=${#GRADLES[@]}" | tee -a "$LOG"
test "${#GRADLES[@]}" -gt 0 || { echo "FATAL: no build.gradle.kts under $GEN" | tee -a "$LOG"; exit 2; }

python3 - "${GRADLES[@]}" <<'PYEOF' | tee -a "$LOG"
import re,sys
paths=sys.argv[1:]
BLOCK='''    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }
'''
patched=0
for p in paths:
    s=open(p,encoding='utf-8').read(); orig=s
    if not re.search(r'android\s*\{', s):
        print('SKIP (no android block): '+p); continue
    if 'useLegacyPackaging' in s:
        s=re.sub(r'useLegacyPackaging\s*=\s*(?:true|false)','useLegacyPackaging = true',s,count=1)
    elif 'packaging {' in s:
        s=re.sub(r'(packaging\s*\{\s*\n)',r'\1        jniLibs {\n            useLegacyPackaging = true\n        }\n',s,count=1)
    else:
        s=re.sub(r'(android\s*\{\s*\n)',r'\1'+BLOCK,s,count=1)
    if s!=orig:
        open(p,'w',encoding='utf-8').write(s); patched+=1
        print('LEGACY_PACKAGING_SET='+p)
    for line in s.splitlines():
        if 'useLegacyPackaging' in line: print('  '+line.strip())
print('LEGACY_PACKAGING_SUMMARY patched=%d candidates=%d'%(patched,len(paths)))
PYEOF

echo "W_X_CONTRACT=jniLibs only; no writable-dir self-release; no exec from app-writable paths" | tee -a "$LOG"
echo "PRODUCT_SHAPE=lib/arm64-v8a/libmusic-dl-sidecar.so" | tee -a "$LOG"
echo "PACK_SUMMARY_OK" | tee -a "$LOG"
