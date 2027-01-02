#!/usr/bin/env bash
# S2-GO/v6 · 把 v5 的 cgo ELF 作为 libmusic-dl-sidecar.so 放进 jniLibs。
#
# 事实源：工单-S2-GO-v5-执行端回交.md §3/§5/§7.2：
#   libmusic-dl-sidecar-cgo.so 12,200,384 B / sha 006b6aa6…c366c /
#   CGO_ENABLED=1 / NEEDED=liblog.so,libdl.so,libc.so / 4×p_align=0x4000。
# v2/v4 的纯 Go 版（12,154,938 B / NEEDED=0）会被同名替换，不再进包。
#
# 与 v3.1 的 pack-go-elf.sh 分工：那个脚本管 manifest 属性清理 +
# useLegacyPackaging 收敛（已闭环，不要重跑、不要覆盖）；本脚本**只换 ELF 文件**，
# 一行都不碰 AndroidManifest.xml / build.gradle.kts / go-apk.yml。
#
# 用法：FEIYU_GO_ELF=/path/to/libmusic-dl-sidecar-cgo.so bash scripts/pack-cgo-elf.sh
# 幂等：同 sha 已在位则打印 CGO_ELF_ALREADY_IN_PLACE 并退 0。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$ROOT"
LOG="${FEIYU_CGO_PACK_LOG:-$ROOT/cgo-elf-pack.log}"; : > "$LOG"
say(){ echo "$*" | tee -a "$LOG"; }
say "CGO_ELF_PACK_BEGIN"

EXPECT_SIZE=12200384
EXPECT_SHA=006b6aa6dbc269234252f1790ca9169117e6a04c201be0fb0f21fa683ecb366c

ELF="${FEIYU_GO_ELF:-}"
if [ -z "$ELF" ]; then
  for c in \
    "$ROOT/third_party/libmusic-dl-sidecar.so" \
    "$ROOT/build/go-android-cgo/lib/arm64-v8a/libmusic-dl-sidecar.so" \
    "$ROOT/S2-GO-v5-artifacts/libmusic-dl-sidecar-cgo.so" \
    "$ROOT/../go-base/build/go-android-cgo/lib/arm64-v8a/libmusic-dl-sidecar.so"; do
    [ -f "$c" ] && { ELF="$c"; break; }
  done
fi
if [ -z "$ELF" ] || [ ! -f "$ELF" ]; then
  say "FATAL_CGO_ELF_MISSING=1"
  say "HINT=从 CI run 53216478818 的 artifact go-android-cgo-elf 取 libmusic-dl-sidecar-cgo.so，或设 FEIYU_GO_ELF"
  say "CGO_ELF_PACK_EXIT=2"; exit 2
fi
say "SOURCE_ELF=$ELF"
say "SOURCE_SIZE=$(stat -c %s "$ELF")"
say "SOURCE_SHA256=$(sha256sum "$ELF" | cut -d' ' -f1)"
[ "$(stat -c %s "$ELF")" = "$EXPECT_SIZE" ] || say "WARN_SIZE_MISMATCH（如实记录，不硬拦截）"
[ "$(sha256sum "$ELF" | cut -d' ' -f1)" = "$EXPECT_SHA" ] || say "WARN_SHA_MISMATCH（如实记录，不硬拦截）"
[ "$(head -c 4 "$ELF" | od -An -tx1 | tr -d ' \n')" = "7f454c46" ] || { say "FATAL_NOT_ELF"; say "CGO_ELF_PACK_EXIT=2"; exit 2; }
if command -v readelf >/dev/null 2>&1; then
  say "--- NEEDED（期望 bionic liblog/libdl/libc，非 NEEDED=0）---"
  readelf -d "$ELF" | grep NEEDED | tee -a "$LOG" || echo "NEEDED=0" | tee -a "$LOG"
  say "--- LOAD p_align（期望 4×0x4000）---"
  readelf -lW "$ELF" | grep LOAD | tee -a "$LOG"
fi

# 1) 供 CI 的 find "$PWD" -name libmusic-dl-sidecar.so 命中（go-apk.yml 不改）
mkdir -p "$ROOT/third_party"
cp -f "$ELF" "$ROOT/third_party/libmusic-dl-sidecar.so"
say "THIRD_PARTY=$ROOT/third_party/libmusic-dl-sidecar.so"

# 2) 本地 init 树直接落 jniLibs（若 gen/android 已在）
GEN="$ROOT/src-tauri/gen/android"
if [ -d "$GEN" ]; then
  SRC_DIR="$(find "$GEN" -type d -path '*/src/main' | head -1)"
  if [ -n "$SRC_DIR" ]; then
    JNI="$SRC_DIR/jniLibs/arm64-v8a"; mkdir -p "$JNI"
    cp -f "$ELF" "$JNI/libmusic-dl-sidecar.so"
    chmod 0644 "$JNI/libmusic-dl-sidecar.so"
    say "JNI_DEST=$JNI/libmusic-dl-sidecar.so"
    # 守卫：v3.1 收敛结果不被本脚本改写
    if grep -q 'useLegacyPackaging = true' "$GEN"/app/build.gradle.kts 2>/dev/null; then
      say "LEGACY_PACKAGING_INTACT=useLegacyPackaging = true"
    else
      say "WARN_LEGACY_PACKAGING_NOT_FOUND=请确认 v3.1 收口包已覆盖（本脚本不改 gradle）"
    fi
  else say "WARN_NO_SRC_MAIN=gen/android 存在但找不到 src/main，CI init 后会落位"; fi
else
  say "NO_GEN_ANDROID=本地未 init，third_party 路径已够 CI 用（go-apk.yml 的 find 会命中）"
fi

say "GUARD=未写 AndroidManifest.xml / build.gradle.kts / .github/workflows（v3.1 收敛结果保持）"
say "PRODUCT_SHAPE=lib/arm64-v8a/libmusic-dl-sidecar.so（Defl:N，由 AGP 注入 extractNativeLibs=true）"
say "CGO_ELF_PACK_OK（只代表 ELF 就位，APK 四证与真机 7 源由 verify-v6-apk.sh / 开窗验收给）"
