#!/usr/bin/env bash
# S1/v2：把 tauri android init 生成的模板值钉到本项目决策值（DR-02 / version-pins §2）。
# 路径口径修正：init 实际生成在 src-tauri/gen/android，其下模块名可能是 songgrab 而非 app，
# 故用 find 兜底定位含 android{}/defaultConfig 的 build.gradle.kts，并打印实际命中路径。
# 幂等：已存在则只改数值，不重复插入；只碰 gen/android 的 gradle 文件，不碰业务源码。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GEN="$ROOT/src-tauri/gen/android"
MIN_SDK="${MIN_SDK:-24}"
TARGET_SDK="${TARGET_SDK:-36}"
NDK_VER="${PINNED_NDK:-}"

test -d "$GEN" || { echo "FATAL: $GEN 不存在（先跑 tauri android init）"; exit 2; }
mapfile -t GRADLES < <(find "$GEN" -maxdepth 2 -name build.gradle.kts -type f | sort)
test "${#GRADLES[@]}" -gt 0 || { echo "FATAL: no build.gradle.kts under $GEN"; exit 2; }
echo "GRADLE_CANDIDATES=${#GRADLES[@]}"
printf '  %s\n' "${GRADLES[@]}"

python3 - "$MIN_SDK" "$TARGET_SDK" "$NDK_VER" "${GRADLES[@]}" <<'PYEOF'
import re, sys
minsdk, targetsdk, ndkver = sys.argv[1], sys.argv[2], sys.argv[3]
paths = sys.argv[4:]

def sub(pattern, repl, s):
    return re.sub(pattern, repl, s, count=1, flags=re.M)

patched = 0
for p in paths:
    s = open(p, encoding='utf-8').read()
    orig = s
    # 只处理含 android 配置块的文件，避免误改 root 的 plugins 块
    if not re.search(r'android\s*\{|defaultConfig', s):
        print('SKIP (no android block): ' + p)
        continue
    if re.search(r'minSdk(?:Version)?\s*[= ]\s*\d+', s):
        s = sub(r'(minSdk(?:Version)?\s*[= ]\s*)\d+', r'\g<1>' + minsdk, s)
    else:
        s = s.replace('defaultConfig {', 'defaultConfig {\n        minSdk = ' + minsdk, 1)
    if re.search(r'targetSdk(?:Version)?\s*[= ]\s*\d+', s):
        s = sub(r'(targetSdk(?:Version)?\s*[= ]\s*)\d+', r'\g<1>' + targetsdk, s)
    else:
        s = s.replace('defaultConfig {', 'defaultConfig {\n        targetSdk = ' + targetsdk, 1)
    if ndkver:
        if re.search(r'ndkVersion\s*[= ]\s*["\']?[0-9.]', s):
            s = sub(r'(ndkVersion\s*[= ]\s*)["\']?[0-9.]+(?:-[\w]+)?["\']?', r'\g<1>"' + ndkver + '"', s)
        else:
            s = s.replace('android {', 'android {\n    ndkVersion = "' + ndkver + '"', 1)
    if s != orig:
        open(p, 'w', encoding='utf-8').write(s)
        patched += 1
        print('PATCHED -> ' + p)
    for line in s.splitlines():
        if re.search(r'minSdk|targetSdk|ndkVersion|compileSdk', line):
            print('  ' + line.strip())
print('PATCH_SUMMARY minSdk=%s targetSdk=%s ndkVersion=%s files=%d/%d'
      % (minsdk, targetsdk, ndkver or '<keep>', patched, len(paths)))
PYEOF
