#!/usr/bin/env bash
# 执行端工具（S2-GO/v3 产生）：AGP 要求的等义写法替代 manifest 的 extractNativeLibs。
#
# 背景（真实报错，CI run 53109265021 / job 164459307568）：
#   Execution failed for task ':app:packageUniversalDebug'
#   > android:extractNativeLibs is set to "true" in AndroidManifest.xml.Avoid setting
#     android:extractNativeLibs="true" explicitly in AndroidManifest.xml, and instead set
#     android.packagingOptions.jniLibs.useLegacyPackaging to true in the build script.
# 产出端 S2-GO/v3 的 pack-go-elf.sh 走的是 manifest 显式属性 → 被 AGP 拒绝。
# 本脚本不改业务代码，只改 gen/android 的构建脚本（构建配置），做到同一语义：
#   .so 在安装时被解压到 nativeLibraryDir（可执行 / 只读），而不是从 base.apk 直接映射。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GEN="$ROOT/src-tauri/gen/android"
LOG="${FEIYU_PACK_LOG:-$ROOT/go-elf-pack.log}"

test -d "$GEN" || { echo "FATAL: $GEN 不存在" | tee -a "$LOG"; exit 2; }

# 1) 去掉 manifest 里被 AGP 拒绝的显式 true 属性（保留其他属性）
MANIFEST="$(find "$GEN" -type f -path '*/src/main/AndroidManifest.xml' | head -1)"
if [ -n "$MANIFEST" ] && grep -q 'android:extractNativeLibs' "$MANIFEST"; then
  python3 - "$MANIFEST" <<'PY' | tee -a "$LOG"
import re, sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()
s2 = re.sub(r'\s*android:extractNativeLibs\s*=\s*"[^"]*"', '', s)
open(p, 'w', encoding='utf-8').write(s2)
print('MANIFEST_ATTR_REMOVED=android:extractNativeLibs')
PY
  echo "MANIFEST=$MANIFEST" | tee -a "$LOG"
else
  echo "MANIFEST_ATTR_ABSENT=ok" | tee -a "$LOG"
fi

# 2) 在模块 build.gradle.kts 的 android { } 里加 packaging { jniLibs { useLegacyPackaging = true } }
mapfile -t GRADLES < <(find "$GEN" -maxdepth 2 -name build.gradle.kts -type f | sort)
python3 - "${GRADLES[@]}" <<'PY' | tee -a "$LOG"
import re, sys
patched = 0
for p in sys.argv[1:]:
    s = open(p, encoding='utf-8').read()
    if 'useLegacyPackaging' in s:
        print('LEGACY_PACKAGING_ALREADY=' + p)
        continue
    m = re.search(r'^android\s*\{', s, flags=re.M)
    if not m:
        continue
    ins = ('\n    packaging {\n        jniLibs {\n'
           '            useLegacyPackaging = true\n'
           '        }\n    }\n')
    s = s[:m.end()] + ins + s[m.end():]
    open(p, 'w', encoding='utf-8').write(s)
    patched += 1
    print('LEGACY_PACKAGING_SET=' + p)
print('LEGACY_PACKAGING_SUMMARY patched=%d' % patched)
PY
