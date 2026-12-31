#!/usr/bin/env bash
# Δ-03 / G5-6：一键脱敏诊断包。工单只贴一个 zip，不靠人工拼日志。
# 用法: bash scripts/diag-bundle.sh <apk-or-empty> [out.zip]
# 产出: <build_id>-<trace_id>.zip，含 bugreport / logcat / 四证 / gate 摘要 / build-meta
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
APK="${1:-}"
WORK="$(mktemp -d /tmp/diag.XXXXXX)"
OUT="${2:-$ROOT/diag-bundle.zip}"
BUILD_ID="$(bash scripts/inject-build-id.sh --print 2>/dev/null || echo unknown)"
TRACE_ID="${TRACE_ID:-$(openssl rand -hex 16 2>/dev/null || echo no-trace)}"
mkdir -p "$WORK"/{log,verify,meta}

# ---- 结构化事件 / logcat（三 tag 归因树 + 崩溃 buffer）----
if command -v adb >/dev/null 2>&1; then
  adb logcat -b main -b system -b crash -d -v threadtime > "$WORK/log/logcat.txt" 2>&1 || true
  adb logcat -s FeiyuCore:* FeiyuBridge:* FeiyuPlayback:* FeiyuCmd:* FeiyuShell:* FeiyuUI:* -d > "$WORK/log/tags.txt" 2>&1 || true
  adb bugreport "$WORK/bugreport.zip" >/dev/null 2>&1 || true
else
  echo "adb 不可用：本包不含设备侧证据" > "$WORK/log/logcat.txt"
fi

# ---- 四证（G4 9 项中的机器可判部分）----
if [ -n "$APK" ] && [ -f "$APK" ]; then
  command -v apksigner >/dev/null && apksigner verify --verbose --print-certs "$APK" > "$WORK/verify/apksigner.txt" 2>&1 || true
  command -v aapt2 >/dev/null && aapt2 dump permissions "$APK" > "$WORK/verify/permissions.txt" 2>&1 || true
  command -v zipalign >/dev/null && zipalign -c -P 16 "$APK" > "$WORK/verify/zipalign.txt" 2>&1 || true
  [ -f scripts/check_elf_alignment.sh ] && bash scripts/check_elf_alignment.sh "$APK" > "$WORK/verify/elf_alignment.txt" 2>&1 || true
fi

# ---- 门禁摘要 ----
[ -f scripts/gate.sh ] && bash scripts/gate.sh G0 G1 G4 G5 > "$WORK/meta/gate.json" 2>"$WORK/meta/gate.summary" || true

# ---- build-meta ----
cat > "$WORK/meta/build-meta.json" <<EOF
{"build_id":"$BUILD_ID","trace_id":"$TRACE_ID","ts":"$(date -u +%FT%TZ)","abi":"${ABI:-unknown}"}
EOF
cp contracts/generated/contracts.snap "$WORK/meta/" 2>/dev/null || true

# ---- 脱敏（G5-4）：URL / token / cookie / 端点一律替换，不把完整地址带出设备 ----
python3 - "$WORK" <<'PY'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1])
pat = [
 (re.compile(r'https?://[^\s"\']+'), 'https://<redacted>'),
 (re.compile(r'(?i)(token|cookie|csrf|authorization|password|secret)([=: ]+)[^\s,;"\']+'), r'\1\2<redacted>'),
 (re.compile(r'\b(?:[0-9a-f]{32,}|\d{1,3}(?:\.\d{1,3}){3})\b'), '<redacted>'),
]
for p in root.rglob('*'):
    if p.is_file() and p.suffix in ('.txt','.json','.log','.snap','.summary'):
        try: s = p.read_text(encoding='utf-8', errors='replace')
        except OSError: continue
        for r,rep in pat: s = r.sub(rep, s)
        p.write_text(s, encoding='utf-8')
print('REDACTED')
PY

(cd "$WORK" && zip -qr "$OUT" .)
echo "DIAG_BUNDLE=$OUT BUILD_ID=$BUILD_ID TRACE_ID=$TRACE_ID"
rm -rf "$WORK"
