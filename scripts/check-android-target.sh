#!/usr/bin/env bash
# G0 第一道：交叉编译探针。按 DR-03 分 NDK 版本分支。
# 用法:
#   bash scripts/check-android-target.sh                     # 用已设好的 CC_*/AR_* 环境
#   NDK_HOME=/path/to/ndk bash scripts/check-android-target.sh   # 自动推 clang/ar
# 注意: RUSTFLAGS 只在 NDK r27 及以下分支用【环境变量】设置，
#      绝不写 .cargo/config.toml（Tauri CLI 会覆盖且静默失效，v4 F-22）。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
TARGET="${TARGET:-aarch64-linux-android}"
ABI="${ABI:-arm64-v8a}"

if [ -n "${NDK_HOME:-}" ]; then
  PRE="$(find "$NDK_HOME/toolchains/llvm/prebuilt" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | head -1)"
  if [ -n "$PRE" ]; then
    export AR_aarch64_linux_android="${AR_aarch64_linux_android:-$PRE/bin/llvm-ar}"
    export CC_aarch64_linux_android="${CC_aarch64_linux_android:-$PRE/bin/aarch64-linux-android24-clang}"
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="${CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER:-$PRE/bin/aarch64-linux-android24-clang}"
    echo "NDK_TOOLCHAIN=$PRE" >&2
  fi
fi

# DR-03 双路径
if [ -f "${NDK_HOME:-}/source.properties" ]; then
  NDKREV="$(grep -m1 '^Pkg.Revision' "${NDK_HOME}/source.properties" | tr -dc '0-9.' | cut -d. -f1)"
  if [ "${NDKREV:-0}" -ge 28 ] 2>/dev/null; then
    echo "DR03_PATH=NDK>=r28 (编译侧默认 16KB 对齐，不需 RUSTFLAGS)" >&2
  else
    echo "DR03_PATH=NDK<=r27 (需 RUSTFLAGS 链接器标志)" >&2
    export RUSTFLAGS="${RUSTFLAGS:--C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384}"
  fi
else
  echo "DR03_PATH=UNKNOWN (NDK_HOME 未给或 source.properties 缺失；仅做裸 check)" >&2
fi

echo "TARGET=$TARGET ABI=$ABI" >&2
if command -v cargo-ndk >/dev/null 2>&1; then
  cargo ndk -t "$ABI" check -p music-dl-sidecar-rs
  RC=$?
else
  cargo check --target "$TARGET" -p music-dl-sidecar-rs --locked
  RC=$?
fi
echo "ANDROID_CHECK_EXIT=$RC" >&2
exit "$RC"
