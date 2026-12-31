#!/usr/bin/env bash
# Δ-11 快速反馈环：source 本文件即可（不要写进 .cargo/config.toml 的 RUSTFLAGS）。
#   source scripts/quick-feedback.sh
# 依据社区实测（8 核 / sccache 0.18）：dev 增量 3.28s vs 7.55s；
# sccache 371 次命中里 369 次是 C/C+++汇编（ring 一类），正命中本包交叉编译痛点；
# release edit-rebuild 311.7s -> 262.1s（lto="thin", -16%）。
set -uo pipefail
export CARGO_INCREMENTAL=1
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/feiyu-target}"   # 会话级大空间，不占 500M 工作区
command -v sccache >/dev/null 2>&1 && export RUSTC_WRAPPER=sccache
export CARGO_PROFILE_DEV_OPT_LEVEL=0
export CARGO_PROFILE_DEV_DEBUG=1
export CARGO_PROFILE_RELEASE_LTO=thin          # 仅当 size 成为瓶颈时改回 true
# 日常用 cargo check / cargo watch -c；测试用 cargo nextest run（保留 cargo test --doc）
echo "QUICK_FEEDBACK_ON target=$CARGO_TARGET_DIR wrapper=${RUSTC_WRAPPER:-none} lto=thin"
