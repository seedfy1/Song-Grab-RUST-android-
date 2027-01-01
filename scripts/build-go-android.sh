#!/usr/bin/env bash
# S2-GO/v2 · Go 后端 android/arm64 ELF 产物（唯一变量）
# 首选路径：CGO_ENABLED=0 纯 Go（基线 buildinfo 就是 CGO_ENABLED=0，net/http 自带 TLS，不依赖 NDK clang）
# 离线：go-src/ 内含 music-lib 全量源码 + x/text 展开，go.mod 两条本地 replace，GOPROXY=off
# 失败再回退 CGO_ENABLED=1 + NDK clang（单列下一轮，不在本脚本里偷偷试）
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GO_SRC="$ROOT/go-src/sidecar"
OUT="$ROOT/build/go-android"
LIB="$OUT/lib/arm64-v8a"
LOG="$OUT/build.log"

mkdir -p "$LIB"
command -v go >/dev/null 2>&1 || { echo "GO_MISSING: 需 Go >=1.25.1（go.mod 声明 1.25.1；基线 buildinfo 1.27.5）" | tee "$LOG"; exit 2; }

echo "GO_VERSION=$(go version)" | tee "$LOG"
echo "GO_SRC=$GO_SRC" | tee -a "$LOG"

export GOPROXY=off GOSUMDB=off GONOSUMDB='*' GOFLAGS=-mod=mod
export CGO_ENABLED=0 GOOS=android GOARCH=arm64
export GOENV=off

cd "$GO_SRC" || exit 2
echo "BUILD_CMD=CGO_ENABLED=0 GOOS=android GOARCH=arm64 GOPROXY=off GOFLAGS=-mod=mod go build" | tee -a "$LOG"

if go build -trimpath -o "$LIB/libmusic-dl-sidecar.so" ./cmd/music-dl-sidecar >>"$LOG" 2>&1; then
  echo "GO_BUILD_EXIT=0" | tee -a "$LOG"
else
  echo "GO_BUILD_EXIT=1" | tee -a "$LOG"
  tail -40 "$LOG"
  exit 1
fi

ELF="$LIB/libmusic-dl-sidecar.so"
echo "ELF_PATH=$ELF" | tee -a "$LOG"
echo "ELF_SIZE=$(stat -c %s "$ELF")" | tee -a "$LOG"
echo "ELF_MAGIC=$(head -c 4 "$ELF" | od -An -tx1 | tr -d ' \n')" | tee -a "$LOG"
[ "$(head -c 4 "$ELF" | od -An -tx1 | tr -d ' \n')" = "7f454c46" ] || { echo "NOT_ELF"; exit 1; }

if command -v readelf >/dev/null 2>&1; then
  echo "--- readelf -h (Class/Machine/Type) ---" | tee -a "$LOG"
  readelf -h "$ELF" | grep -E 'Class:|Machine:|Type:' | tee -a "$LOG"
  echo "--- readelf -lW (LOAD p_align) ---" | tee -a "$LOG"
  readelf -lW "$ELF" | grep -E 'LOAD|Align' | tee -a "$LOG"
  # 16KB 页对齐只如实报告，不硬断言：Go linker 的 p_align 由工具链版本决定，
  # 打包侧 zipalign -c -P 16 / check_elf_alignment.sh 仍是独立一件事（S1/v5 已验）。
else
  echo "READELF_MISSING: 仅打印 ELF 魔数与体积，p_align 校验留 CI" | tee -a "$LOG"
fi

if command -v file >/dev/null 2>&1; then echo "FILE_TYPE=$(file -b "$ELF")" | tee -a "$LOG"; fi

echo "PRODUCT_SHAPE=lib/arm64-v8a/libmusic-dl-sidecar.so" | tee -a "$LOG"
echo "W_X_NOTE=进包形态；能否 exec 由 v3 用 nativeLibraryDir + mount|grep noexec 验收，本脚本不宣称" | tee -a "$LOG"
echo "ANDROID_BUILD_OK" | tee -a "$LOG"
