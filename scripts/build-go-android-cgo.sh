#!/usr/bin/env bash
# S2-GO/v5 · 唯一变量：CGO_ENABLED=1 + NDK clang 重编 Go ELF，修 Android DNS 解析。
#
# 事实源：window-acceptance.md 7 源表 / 工单-S2-GO-v4 §7.4：
#   CGO_ENABLED=0 纯 Go 解析器在 Android 无 /etc/resolv.conf → [::1]:53 refused。
# 目标：让 Go net 走 cgo getaddrinfo（bionic/netd），真机 7 源能出 ok:true。
#
# 用法（在 Go 独立根 /root/w/go-base 或能取到 go-src 的树内）：
#   NDK_HOME=/path/to/ndk/28.2.13676358 bash scripts/build-go-android-cgo.sh
# 产物：build/go-android-cgo/lib/arm64-v8a/libmusic-dl-sidecar.so
# 判据在真机，不由本脚本宣称；EXIT=0 只代表编出 ELF 且形态取证齐。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC="${FEIYU_GO_SRC:-$ROOT/go-src/sidecar}"
OUT="$ROOT/build/go-android-cgo/lib/arm64-v8a"
LOG="${FEIYU_CGO_LOG:-$ROOT/go-cgo-build.log}"
: > "$LOG"
say() { echo "$*" | tee -a "$LOG"; }

say "CGO_BUILD_BEGIN"
say "ROOT=$ROOT"
say "GO_SRC=$SRC"

command -v go >/dev/null 2>&1 || { say "FATAL_GO_MISSING=1"; say "CGO_BUILD_EXIT=127"; exit 127; }
say "GO_VERSION=$(go version)"

test -f "$SRC/go.mod" || { say "FATAL_GO_MOD_MISSING=$SRC/go.mod"; say "HINT=把 S2-GO/v2 包的 go-src/ 放在树内，或设 FEIYU_GO_SRC"; say "CGO_BUILD_EXIT=2"; exit 2; }

NDK="${NDK_HOME:-${ANDROID_HOME:-}/ndk/28.2.13676358}"
PRE="$(find "$NDK/toolchains/llvm/prebuilt" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | head -1)"
CC_BIN="$PRE/bin/aarch64-linux-android24-clang"
if [ ! -x "$CC_BIN" ]; then
  say "FATAL_NDK_CLANG_MISSING=$CC_BIN"
  say "HINT=NDK_HOME 指向 ndk/28.2.13676358（r28c），prebuilt 目录随 host 为 linux-x86_64 或 linux-arm64"
  say "CGO_BUILD_EXIT=2"; exit 2
fi
say "NDK_PREBUILT=$PRE"
say "CC=$CC_BIN"
say "CXX=$PRE/bin/aarch64-linux-android24-clang++"

mkdir -p "$OUT"
cd "$SRC" || { say "CGO_BUILD_EXIT=2"; exit 2; }
say "--- go.mod replace（本地直编，不经代理）---"
grep -E '^replace|music-lib|x/text' go.mod | tee -a "$LOG"

# 方案 C 的 cgo 分支：GOPROXY=off + 本地 replace 不变，只把 CGO 打开并钉 NDK clang
env CGO_ENABLED=1 \
    GOOS=android GOARCH=arm64 \
    CC="$CC_BIN" CXX="$PRE/bin/aarch64-linux-android24-clang++" \
    GOPROXY=off GOFLAGS=-mod=mod \
    go build -trimpath -o "$OUT/libmusic-dl-sidecar.so" ./cmd/music-dl-sidecar > "$LOG.tmp" 2>&1
EX=$?
cat "$LOG.tmp" | tee -a "$LOG"; rm -f "$LOG.tmp"
say "GO_BUILD_EXIT=$EX"
[ "$EX" -eq 0 ] || { say "HINT=真失败按 INV-08 单列一轮查 clang sysroot / Go 源码，不同时改第二个变量"; exit "$EX"; }

ELF="$OUT/libmusic-dl-sidecar.so"
say "ELF_SIZE=$(stat -c %s "$ELF")"
say "ELF_SHA256=$(sha256sum "$ELF" | cut -d' ' -f1)"
say "ELF_MAGIC=$(head -c 4 "$ELF" | od -An -tx1 | tr -d ' \n')"
if command -v readelf >/dev/null 2>&1; then
  readelf -h "$ELF" | grep -E 'Class:|Type:|Machine:' | tee -a "$LOG"
  echo "--- INTERP / NEEDED（cgo 版应有 bionic libc/libdl；v2 纯 Go 版 NEEDED=0）---" | tee -a "$LOG"
  readelf -d "$ELF" | grep -E 'NEEDED|RPATH|RUNPATH' | tee -a "$LOG" || echo "NEEDED=0" | tee -a "$LOG"
  echo "--- LOAD p_align ---" | tee -a "$LOG"
  readelf -lW "$ELF" | grep LOAD | tee -a "$LOG"
fi
if command -v go >/dev/null 2>&1; then
  echo "--- go version -m ---" | tee -a "$LOG"
  go version -m "$ELF" 2>/dev/null | grep -E 'CGO_ENABLED|GOOS|GOARCH|go1\.' | tee -a "$LOG"
fi
say "PRODUCT_SHAPE=lib/arm64-v8a/libmusic-dl-sidecar.so"
say "VERIFY_ON_DEVICE=$ELF search --source bilibili --keyword hello --limit 3 → 期望 ok:true 且条数>0"
say "CGO_BUILD_OK（只代表编出 ELF，DNS 是否可用由真机判据给）"
