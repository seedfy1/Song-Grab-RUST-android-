#!/usr/bin/env bash
# G0 第一道：Android 交叉编译探针。按 DR-03 分 NDK 版本分支。
# 用法:
#   bash scripts/check-android-target.sh                        # 用已设好的 CC_*/AR_* 环境
#   NDK_HOME=/path/to/ndk bash scripts/check-android-target.sh  # 自动推 clang/ar
# 注意: RUSTFLAGS 只在 NDK r27 及以下分支用【环境变量】设置，
#       绝不写 .cargo/config.toml（Tauri CLI 会覆盖且静默失效，v4 F-22）。
# v2 修正（执行端 S0/v1 工单证据）：本仓没有根 Cargo.toml，只有
#   music-dl-sidecar-rs/ 与 src-tauri/ 各一份。必须在 crate 目录内运行，
#   否则报 could not find 'Cargo.toml'、ANDROID_CHECK_EXIT=101。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CRATE="$ROOT/music-dl-sidecar-rs"
TARGET="${TARGET:-aarch64-linux-android}"
ABI="${ABI:-arm64-v8a}"

if [ ! -f "$CRATE/Cargo.toml" ]; then
  echo "FATAL: $CRATE/Cargo.toml 不存在（先铺桌面基线再覆盖补丁包）" >&2
  echo "ANDROID_CHECK_EXIT=2" >&2
  exit 2
fi

if [ -n "${NDK_HOME:-}" ]; then
  PRE="$(find "$NDK_HOME/toolchains/llvm/prebuilt" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | head -1)"
  if [ -n "$PRE" ]; then
    AR="$(find "$PRE/bin" -maxdepth 1 -name 'llvm-ar' -type f 2>/dev/null | head -1)"
    # minSdk 24 对应的 clang；不同 NDK 补丁版本命名一致，仍做兜底查找
    CLANG="$(find "$PRE/bin" -maxdepth 1 -name 'aarch64-linux-android24-clang' -type f 2>/dev/null | head -1)"
    [ -z "$CLANG" ] && CLANG="$(find "$PRE/bin" -maxdepth 1 -name 'aarch64-linux-android*-clang' -type f 2>/dev/null | sort | head -1)"
    [ -n "$AR" ] && export AR_aarch64_linux_android="${AR_aarch64_linux_android:-$AR}"
    if [ -n "$CLANG" ]; then
      export CC_aarch64_linux_android="${CC_aarch64_linux_android:-$CLANG}"
      export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="${CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER:-$CLANG}"
    fi
    echo "NDK_TOOLCHAIN=$PRE" >&2
    echo "NDK_AR=${AR:-<none>} NDK_CLANG=${CLANG:-<none>}" >&2
  fi
fi

# DR-03 双路径：编译侧（NDK 版本决定）与打包侧（独立）分开处理
if [ -f "${NDK_HOME:-}/source.properties" ]; then
  # S0/v5 工单 §6 修复：原写法会把 "Pkg.Revision" 里的点一并保留，
  # 导致 cut -d. -f1 得空串、r28 被误判进 <=r27 分支。改为先剥等号右侧再取主版本。
  NDKREV="$(grep -m1 '^Pkg.Revision' "${NDK_HOME}/source.properties" | sed 's/.*= *//' | cut -d. -f1)"
  if [ "${NDKREV:-0}" -ge 28 ] 2>/dev/null; then
    echo "DR03_PATH=NDK>=r28 (编译侧默认 16KB 对齐，不需 RUSTFLAGS)" >&2
  else
    echo "DR03_PATH=NDK<=r27 (需 RUSTFLAGS 链接器标志)" >&2
    export RUSTFLAGS="${RUSTFLAGS:--C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384}"
  fi
else
  echo "DR03_PATH=UNKNOWN (NDK_HOME 未给或 source.properties 缺失；仅做裸 check)" >&2
fi

echo "TARGET=$TARGET ABI=$ABI CRATE=$CRATE" >&2
# 关键：crate 内运行，不用 -p（无 workspace 根）
cd "$CRATE"
if command -v cargo-ndk >/dev/null 2>&1; then
  cargo ndk -t "$ABI" check
  RC=$?
else
  cargo check --target "$TARGET" --locked
  RC=$?
fi
echo "ANDROID_CHECK_EXIT=$RC" >&2
exit "$RC"
