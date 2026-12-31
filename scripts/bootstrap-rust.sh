#!/usr/bin/env bash
# A 侧（我侧自检环境）一键重建，非用户出包环境。
# 实测可用镜像：USTC rust-static（static.rust-lang.org / crates.io 均 403）。
set -euo pipefail
export RUSTUP_DIST_SERVER=https://mirrors.ustc.edu.cn/rust-static
export RUSTUP_UPDATE_ROOT=https://mirrors.ustc.edu.cn/rust-static/rustup
export RUSTUP_HOME="${RUSTUP_HOME:-/tmp/rustup}"
export CARGO_HOME="${CARGO_HOME:-/tmp/cargo}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/target}"

curl -sSf "$RUSTUP_UPDATE_ROOT/rustup-init.sh" -o /tmp/rustup-init.sh
sh /tmp/rustup-init.sh -y --no-modify-path --default-toolchain stable --profile minimal
"$CARGO_HOME/bin/rustup" target add \
  aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android

mkdir -p "$CARGO_HOME"
cat > "$CARGO_HOME/config.toml" <<'EOF'
[source.crates-io]
replace-with = "ustc"
[source.ustc]
registry = "sparse+https://mirrors.ustc.edu.cn/crates.io-index/"
[net]
git-fetch-with-cli = true
EOF
export PATH="$CARGO_HOME/bin:$PATH"
rustc -V; cargo -V; rustup target list --installed
echo "BOOTSTRAP_OK（工具链在会话级空间，重启即失；产物与脚本落工作区持久化）"
