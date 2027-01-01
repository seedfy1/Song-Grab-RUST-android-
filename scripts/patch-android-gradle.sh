#!/usr/bin/env bash
# S1：把 tauri android init 生成的模板值钉到本项目决策值（DR-02 / version-pins §2）。
# 幂等：已存在则只改数值，不重复插入；只碰 gen/android 的 gradle 文件，不碰业务源码。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GRADLE="$ROOT/gen/android/app/build.gradle.kts"
MIN_SDK="${MIN_SDK:-24}"
TARGET_SDK="${TARGET_SDK:-36}"
NDK_VER="${PINNED_NDK:-}"

test -f "$GRADLE" || { echo "FATAL: $GRADLE 不存在（先跑 tauri android init）"; exit 2; }

python3 - "$GRADLE" "$MIN_SDK" "$TARGET_SDK" "$NDK_VER" <<'PYEOF'
import re, sys
p, minsdk, targetsdk, ndkver = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
s = open(p, encoding='utf-8').read()
orig = s

def sub(pattern, repl, s):
    return re.sub(pattern, repl, s, count=1, flags=re.M)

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
print('PATCHED minSdk=%s targetSdk=%s ndkVersion=%s -> %s' % (minsdk, targetsdk, ndkver or '<keep>', p))
for line in s.splitlines():
    if re.search(r'minSdk|targetSdk|ndkVersion|compileSdk', line):
        print('  ' + line.strip())
PYEOF
