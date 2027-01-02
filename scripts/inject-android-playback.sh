#!/usr/bin/env bash
# S3/v1：在 tauri android init 之后注入同进程 Media3 播放层（Kotlin + Manifest + Gradle）。
# INV-07：init 仅一次；本脚本幂等，重复执行不重复插入权限/依赖/服务声明。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GEN="$ROOT/src-tauri/gen/android"
PLAYBACK_SRC="$ROOT/android/playback"
PKG="com.songgrab.app"
MEDIA3_VER="${MEDIA3_VER:-1.6.1}"

test -d "$GEN" || { echo "FATAL: $GEN 不存在（先跑 tauri android init）"; exit 2; }
test -f "$PLAYBACK_SRC/FeiyuPlaybackService.kt" || { echo "FATAL: 缺 FeiyuPlaybackService.kt"; exit 2; }
test -f "$PLAYBACK_SRC/FeiyuPlaybackBridge.kt" || { echo "FATAL: 缺 FeiyuPlaybackBridge.kt"; exit 2; }

MANIFEST="$(find "$GEN" -path '*/src/main/AndroidManifest.xml' -type f | head -1)"
GRADLE="$(find "$GEN" -maxdepth 3 -name 'build.gradle.kts' -type f | while read -r f; do grep -q 'dependencies' "$f" && echo "$f"; done | head -1)"
test -n "$MANIFEST" || { echo "FATAL: AndroidManifest.xml not found"; exit 2; }
test -n "$GRADLE" || { echo "FATAL: app build.gradle.kts not found"; exit 2; }
echo "MANIFEST=$MANIFEST"
echo "APP_GRADLE=$GRADLE"

KDIR="$GEN/app/src/main/java/com/songgrab/app"
mkdir -p "$KDIR"
cp -f "$PLAYBACK_SRC/FeiyuPlaybackService.kt" "$PLAYBACK_SRC/FeiyuPlaybackBridge.kt" "$KDIR/"
echo "KOTLIN_INSTALLED=2 -> $KDIR"

python3 - "$MANIFEST" "$GRADLE" "$PKG" "$MEDIA3_VER" <<'PYEOF'
import sys, re
manifest, gradle, pkg, ver = sys.argv[1:5]

s = open(manifest, encoding='utf-8').read()
orig = s
perms = [
    'android.permission.FOREGROUND_SERVICE',
    'android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK',
    'android.permission.POST_NOTIFICATIONS',
]
# 权限必须位于 <manifest> 之后、<application> 之前
ins = ''.join(f'    <uses-permission android:name="{p}" />\n' for p in perms if p not in s)
if ins:
    idx = s.find('<application')
    if idx < 0:
        raise SystemExit('FATAL: <application> not found in manifest')
    s = s[:idx] + ins + s[idx:]
service = '''    <service
        android:name="com.songgrab.app.FeiyuPlaybackService"
        android:exported="false"
        android:foregroundServiceType="mediaPlayback" />
'''
if 'FeiyuPlaybackService' not in s:
    s = s.replace('</application>', service + '    </application>', 1)
if s != orig:
    open(manifest, 'w', encoding='utf-8').write(s)
    print('MANIFEST_PATCHED')
else:
    print('MANIFEST_ALREADY_DONE')
for line in s.splitlines():
    if any(k in line for k in ('FOREGROUND_SERVICE', 'POST_NOTIFICATIONS', 'FeiyuPlaybackService', 'foregroundServiceType')):
        print('  ' + line.strip())

g = open(gradle, encoding='utf-8').read()
gorig = g
dep_lines = [
    f'    implementation("androidx.media3:media3-exoplayer:{ver}")',
    f'    implementation("androidx.media3:media3-session:{ver}")',
]
add = [d for d in dep_lines if d.split('"')[1] not in g]
if add:
    m = re.search(r'dependencies\s*\{', g)
    if not m:
        raise SystemExit('FATAL: dependencies block not found in gradle')
    g = g[:m.end()] + '\n' + '\n'.join(add) + g[m.end():]
    open(gradle, 'w', encoding='utf-8').write(g)
    print('GRADLE_PATCHED')
else:
    print('GRADLE_ALREADY_DONE')
for line in g.splitlines():
    if 'androidx.media3' in line:
        print('  ' + line.strip())
PYEOF
echo "INJECT_PLAYBACK_DONE"
