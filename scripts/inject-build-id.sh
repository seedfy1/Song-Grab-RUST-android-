#!/usr/bin/env bash
# Δ-03：build_id = <commit>-<version_pins_hash>-<abi>
# 用法: bash scripts/inject-build-id.sh --print          # 只打印
#       bash scripts/inject-build-id.sh --write <file>   # 写 build-meta.json
# S1 起把同一值写入 AndroidManifest meta-data（feiyu.build_id）与 APK 名，
# 崩溃事件、日志每条、归档目录共用此值，保证符号表与提交可匹配。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
COMMIT="$(git rev-parse --short=12 HEAD 2>/dev/null || echo nogit)"
if [ -f docs/version-pins.md ]; then
  HASH="$(sha256sum docs/version-pins.md | cut -c1-12)"
else
  HASH="nopins"
fi
ABI="${ABI:-arm64-v8a}"
BUILD_ID="$COMMIT-$HASH-$ABI"
case "${1:-}" in
  --print) echo "$BUILD_ID" ;;
  --write)
    F="${2:-artifacts/build-meta.json}"
    mkdir -p "$(dirname "$F")"
    cat > "$F" <<EOF
{"build_id":"$BUILD_ID","commit":"$COMMIT","version_pins_hash":"$HASH","abi":"$ABI","ts":"$(date -u +%FT%TZ)"}
EOF
    echo "WROTE $F ($BUILD_ID)" ;;
  *) echo "$BUILD_ID" ;;
esac
