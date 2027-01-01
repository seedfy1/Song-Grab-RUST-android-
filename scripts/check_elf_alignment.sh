#!/usr/bin/env bash
# S2-GO/v3.1 收编：v3 的 go-apk.yml 引用了本脚本但包里没有（执行端 v3 轮次补齐）。
# AOSP 口径：解出 APK 内每个 lib/*/*.so，用 readelf -lW 取各 LOAD 段的 p_align，
# 要求 ≥16KB(0x4000) 且为 16KB 倍数；判 ALIGNED / UNALIGNED。
# 只读 APK，不改包、不写应用数据目录；临时文件放会话级临时目录。
set -uo pipefail
APK="${1:-}"
if [ -z "$APK" ] || [ ! -f "$APK" ]; then
  echo "usage: bash scripts/check_elf_alignment.sh <apk>"; exit 2
fi
command -v readelf >/dev/null 2>&1 || { echo "READELF_MISSING"; exit 2; }
command -v unzip >/dev/null 2>&1 || { echo "UNZIP_MISSING"; exit 2; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mapfile -t LIBS < <(unzip -Z1 "$APK" | grep -E '^lib/[^/]+/[^/]+\.so$' | sort)
echo "ELF_LIB_COUNT=${#LIBS[@]}"
[ "${#LIBS[@]}" -gt 0 ] || { echo "check_elf_alignment: NO_LIBS"; exit 1; }

ALL_OK=1
for entry in "${LIBS[@]}"; do
  echo "--- $entry ---"
  out="$TMP/$(echo "$entry" | tr '/' '_')"
  unzip -p "$APK" "$entry" > "$out" 2>/dev/null || { echo "EXTRACT_FAILED=$entry"; ALL_OK=0; continue; }
  aligns="$(readelf -lW "$out" | awk '/^  LOAD|^ LOAD|^LOAD/ {print $NF}' | tr '\n' ' ' | sed 's/ *$//')"
  echo "LOAD_ALIGN=$aligns"
  if [ -z "$aligns" ]; then echo "NO_LOAD_SEGMENTS=$entry"; ALL_OK=0; continue; fi
  ok=1
  for a in $aligns; do
    v=$(( a ))
    if [ "$v" -lt 16384 ] || [ $(( v % 16384 )) -ne 0 ]; then ok=0; fi
  done
  if [ "$ok" -eq 1 ]; then echo "ALIGNED_OK (>= 16KB, 16KB 倍数)";
  else echo "UNALIGNED_BAD=$entry"; ALL_OK=0; fi
done

if [ "$ALL_OK" -eq 1 ]; then echo "check_elf_alignment: ALIGNED"; exit 0;
else echo "check_elf_alignment: UNALIGNED"; exit 1; fi
