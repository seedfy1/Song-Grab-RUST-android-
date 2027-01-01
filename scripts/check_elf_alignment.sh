#!/usr/bin/env bash
# 执行端工具（S2-GO/v3 产生）：检查 APK 内所有 .so 的 16KB 页对齐（LOAD 段 p_align >= 0x4000）。
# 用法: bash scripts/check_elf_alignment.sh <apk-path>
# 输出: 每个 .so 的 LOAD 段 p_align；末尾 ALIGNED / UNALIGNED。
# 判据（Android 15+ 16KB page）：每个可加载段的 p_align 必须是 0x4000 的整数倍。
set -uo pipefail

APK="${1:-}"
[ -n "$APK" ] && [ -f "$APK" ] || { echo "USAGE: check_elf_alignment.sh <apk>"; exit 2; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 取出 APK 里所有 lib/*.so
unzip -q -o "$APK" 'lib/*' -d "$TMP" 2>/dev/null || true
mapfile -t SOS < <(find "$TMP" -type f -name '*.so' | sort)
if [ "${#SOS[@]}" -eq 0 ]; then
  echo "check_elf_alignment: NO_SO_IN_APK"
  exit 1
fi

BAD=0
for so in "${SOS[@]}"; do
  rel="${so#$TMP/}"
  echo "--- $rel ---"
  if ! command -v readelf >/dev/null 2>&1; then
    echo "READELF_MISSING"; BAD=1; continue
  fi
  aligns="$(readelf -lW "$so" 2>/dev/null | awk '/LOAD/{print $NF}')"
  echo "LOAD_ALIGN=$(echo "$aligns" | tr '\n' ' ')"
  ok=1
  for a in $aligns; do
    # readelf 打印 0x 前缀十六进制；bash 算术直接接受 0x10000
    v=$((a)) 2>/dev/null || v=0
    if [ "$v" -lt 16384 ] || [ $((v % 16384)) -ne 0 ]; then ok=0; fi
  done
  if [ "$ok" -eq 1 ] && [ -n "$aligns" ]; then
    echo "  ALIGNED_OK (>= 16KB, 16KB 倍数)"
  else
    echo "  UNALIGNED (存在 < 16KB 或非 16KB 倍数的 LOAD 段)"
    BAD=1
  fi
done

if [ "$BAD" -eq 0 ]; then
  echo "check_elf_alignment: ALIGNED"
  exit 0
else
  echo "check_elf_alignment: UNALIGNED"
  exit 1
fi
