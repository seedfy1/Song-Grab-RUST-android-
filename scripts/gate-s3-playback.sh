#!/usr/bin/env bash
# S3 播放层静态门禁（G5-7 / INV-01/03/05/07 / F-07/F-08）：
# 检查 Kotlin 播放层、Manifest 权限/前台服务类型、Gradle Media3 依赖、注入脚本、
# Rust JNI 桥与前端唯一遥控器接线；skipped/info 不计 pass。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
PASS=0; FAIL=0
check() {
  local name="$1" file="$2" pat="$3"
  if [ -f "$file" ] && grep -qE "$pat" "$file"; then
    echo "PASS $name"; PASS=$((PASS+1))
  else
    echo "FAIL $name ($file missing or pattern not found: $pat)"; FAIL=$((FAIL+1))
  fi
}
check S3-01 android/playback/FeiyuPlaybackService.kt 'class FeiyuPlaybackService : MediaSessionService\(\)'
check S3-02 android/playback/FeiyuPlaybackService.kt 'setForegroundServiceTimeoutMs\(600_000L\)'
check S3-03 android/playback/FeiyuPlaybackService.kt 'pauseAllPlayersAndStopSelf\(\)'
check S3-04 android/playback/FeiyuPlaybackService.kt 'setAudioAttributes\('
check S3-05 android/playback/FeiyuPlaybackService.kt 'DefaultMediaNotificationProvider'
check S3-06 android/playback/FeiyuPlaybackBridge.kt '@JvmStatic'
check S3-07 scripts/inject-android-playback.sh 'FOREGROUND_SERVICE_MEDIA_PLAYBACK'
check S3-08 scripts/inject-android-playback.sh 'foregroundServiceType="mediaPlayback"'
check S3-09 scripts/inject-android-playback.sh 'androidx\.media3:media3-session'
check S3-10 src-tauri/src/l6_android_playback.rs 'catch_unwind'
check S3-11 src-tauri/src/l6_android_playback.rs 'jni_handle\(\)'
check S3-12 src-tauri/src/l6_android_playback.rs 'feiyu_playback_command'
check S3-13 src-tauri/Cargo.toml 'jni = "0\.21"'
check S3-14 src-tauri/src/lib.rs 'feiyu_playback_command,'
check S3-15 src/nativeAudio.js 'feiyu_playback_command'
check S3-16 src/index.html 'nativeAudio\.js'
check S3-17 src/player.js 'nativeAudioActive\(\)'
check S3-18 src-tauri/src/l0/android_log.rs 'playback layer ready \(S3\)'

# 注入后的生成树也要核对（若已 init）
MANIFEST="$(find src-tauri/gen/android -path '*/src/main/AndroidManifest.xml' -type f 2>/dev/null | head -1)"
if [ -n "$MANIFEST" ]; then
  check S3-19 "$MANIFEST" 'FOREGROUND_SERVICE_MEDIA_PLAYBACK'
  check S3-20 "$MANIFEST" 'FeiyuPlaybackService'
  check S3-21 "$MANIFEST" 'foregroundServiceType="mediaPlayback"'
fi
printf '{"gate":"S3-playback","pass":%d,"fail":%d,"skipped":0,"info":0}\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
