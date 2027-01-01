#!/usr/bin/env bash
# S2-GO/v1 门禁：Go 基线口径（独立树，不引 Android 侧 contracts/ 与 CI workflow）
# 用法: bash scripts/gate.sh G0 G1 G4 G5   （不带参数跑全部）
# 输出: 结构化 JSON 摘要（工单直接贴摘要，不贴散日志）
# 纪律: 缺工具标 skipped 并给原因，不把 skipped 伪装成 pass；
#       基线等价性口径是 38/0（equivalence_static.py），不是 Rust 内嵌版的 39/0。
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
LEVELS="${*:-G0 G1 G4 G5 G6}"
PYTHON="${PYTHON:-python3}"
declare -a RESULTS=()

rec() { RESULTS+=("{\"level\":\"$1\",\"id\":\"$2\",\"status\":\"$3\",\"detail\":$(python3 -c 'import json,sys;print(json.dumps(sys.argv[1]))' "${4:-}")}"); }
have() { command -v "$1" >/dev/null 2>&1; }
run_chk() { local lv="$1" id="$2"; shift 2
  if "$@" >/tmp/gate.out 2>&1; then rec "$lv" "$id" pass "ok"
  else rec "$lv" "$id" fail "$(tail -c 600 /tmp/gate.out | tr '\n' ' ')"; fi; }
skip() { rec "$1" "$2" skipped "$3"; }

EXE="src-tauri/binaries/music-dl-sidecar-x86_64-pc-windows-msvc.exe"
EMBED="src-tauri/src/l1/embedded_sidecar.rs"
CARGO="src-tauri/Cargo.toml"

for L in $LEVELS; do
case "$L" in
G0)
  # 工具链：本机（手机/proot）缺的项如实 skipped，CI x86_64 runner 才具备
  if have go; then rec G0 go_version pass "$(go version 2>/dev/null)";
  else skip G0 go_version "本机无 Go 工具链；基线 buildinfo 实证 go1.27.5，CI runner 装"; fi
  if have java; then rec G0 java pass "$(java -version 2>&1 | head -1)";
  else skip G0 java "本机无 java；JDK 17 只在 CI runner"; fi
  # 基线套件硬依赖：jsdom 26 + Pillow，干净机器首跑前必须装（见 docs/version-pins.md）
  if node -e "require('jsdom')" >/dev/null 2>&1; then rec G0 jsdom26 pass "jsdom 可加载";
  else skip G0 jsdom26 "npm i jsdom@26 --no-save 后重跑（test_desktop_behavior.py 依赖）"; fi
  if "$PYTHON" -c "import PIL" >/dev/null 2>&1; then rec G0 pillow pass "Pillow 可加载";
  else skip G0 pillow "pip install --break-system-packages pillow 后重跑（test_ui_tauri_static.py 依赖）"; fi
  # 判据①：PE 形态静态取证（不执行 exe）
  if [ -f "$EXE" ]; then
    sz=$(stat -c %s "$EXE" 2>/dev/null || echo 0)
    magic=$(head -c 2 "$EXE" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    if [ "$sz" = "13508608" ] && [ "$magic" = "4d5a" ]; then
      rec G0 criteria1_pe pass "13508608 B, MZ"
    else rec G0 criteria1_pe fail "size=$sz magic=$magic"; fi
  else rec G0 criteria1_pe fail "sidecar exe 缺失"; fi
  ;;
G1)
  # 27 套件 = 26 个 tests/test_*.py + 1 个冻结参考 equivalence_static.py
  for t in tests/test_*.py music-dl-sidecar-rs/tests/equivalence_static.py; do
    [ -f "$t" ] && run_chk G1 "static:$t" "$PYTHON" "$t"
  done
  # 判据②：include_bytes! + cfg 门 + 自释放链 + 生产装配 StdCommandRunner
  if [ -f "$EMBED" ] && [ -f src-tauri/src/lib.rs ]; then
    if grep -q 'cfg(all(windows, target_arch = "x86_64", target_env = "msvc"))' "$EMBED" \
       && grep -q 'include_bytes!' "$EMBED" \
       && grep -q 'pub fn release_path' "$EMBED" \
       && grep -q 'pub fn needs_write' "$EMBED" \
       && grep -q 'pub fn ensure_at' "$EMBED" \
       && grep -q 'StdCommandRunner::default()' src-tauri/src/lib.rs; then
      rec G1 criteria2_embed_chain pass "Windows PE 自释放 + 子进程装配齐"
    else rec G1 criteria2_embed_chain fail "自释放链或装配缺项"; fi
  else rec G1 criteria2_embed_chain fail "embedded_sidecar.rs / lib.rs 缺失"; fi
  # 判据③：无 Rust 进程内后端接线
  if [ -f "$CARGO" ]; then
    if ! grep -q 'music-dl-sidecar-rs' "$CARGO" \
       && ! grep -rq 'music_dl_sidecar_rs' src-tauri/src 2>/dev/null \
       && [ "$(find . -name '*.so' -o -name '*.dll' -o -name '*.dylib' | wc -l)" -eq 0 ]; then
      rec G1 criteria3_no_rust_runner pass "无 rust-rs 依赖 / 无 .so / 无 runner 接线"
    else rec G1 criteria3_no_rust_runner fail "检测到 Rust 进程内接线残留"; fi
  else rec G1 criteria3_no_rust_runner fail "src-tauri/Cargo.toml 缺失"; fi
  ;;
G4)
  for t in apksigner zipalign aapt2; do
    if have "$t"; then rec G4 "have:$t" pass; else skip G4 "have:$t" "未安装（Android 出包侧四证，v2 起）"; fi
  done
  [ -f docs/version-pins.md ] && rec G4 version_pins pass || rec G4 version_pins fail
  [ -f docs/decisions/ADR-0008.md ] && rec G4 adr0008 pass || rec G4 adr0008 fail
  ;;
G5)
  [ -f docs/runbooks/FEIYU_GO_PE_HOST_MISMATCH.md ] && rec G5-1 pe_host_runbook pass || rec G5-1 pe_host_runbook fail
  [ -f S2-GO-DELIVERY.md ] && rec G5-2 delivery_note pass || rec G5-2 delivery_note fail
  # 本轮证据目录由执行端单独回交，不在源码树内 → info，不伪装成 pass
  if [ -d S2-GO-v1-artifacts ]; then rec G5-3 artifacts pass "证据目录在树内";
  else rec G5-3 artifacts info "证据目录由执行端单独回交（S2-GO-v1-artifacts/）"; fi
  rec G5-4 diag_bundle info "基线无 diag-bundle.sh；v3 装机后由 Android 收口包补"
  ;;
G6)
  # S2-GO/v2：Go 源码形态门禁（唯一变量 = 源码收口 + 离线构建链）
  GS="go-src/sidecar"; GM="go-src/music-lib"; GX="go-src/x-text/golang.org/x/text@v0.39.0"
  n_s=$(find "$GS" -type f 2>/dev/null | wc -l)
  n_m=$(find "$GM" -type f 2>/dev/null | wc -l)
  n_g=$(find "$GM" -name '*.go' -type f 2>/dev/null | wc -l)
  n_x=$(find "$GX" -type f 2>/dev/null | wc -l)
  if [ "$n_s" -eq 21 ] && [ "$n_m" -eq 220 ] && [ "$n_g" -eq 212 ] && [ "$n_x" -eq 488 ]; then
    rec G6 src_file_counts pass "sidecar=21 music-lib=220(212 .go) x-text=488"
  else rec G6 src_file_counts fail "sidecar=$n_s music-lib=$n_m(.go=$n_g) x-text=$n_x"; fi

  GOMOD="$GS/go.mod"; GOSUM="$GS/go.sum"
  if [ -f "$GOMOD" ] && [ -f "$GOSUM" ] \
     && grep -q '^replace github.com/guohuiyuan/music-lib => ../music-lib' "$GOMOD" \
     && grep -q '^replace golang.org/x/text => ../x-text/golang.org/x/text@v0.39.0' "$GOMOD" \
     && grep -q '^go 1.25.1$' "$GOMOD" \
     && [ "$(wc -l < "$GOSUM")" -eq 4 ] \
     && grep -q 'KLnAK7mRAq+qNNTFu/zYrSVZIZvY6wM1rQ/cTRXnqgw=' "$GOSUM" \
     && grep -q 'UbZz4pLOvn600D6Oh6GGEI6VAmndrEBLv8/6BEXzyus=' "$GOSUM"; then
    rec G6 gomod_replace_sum pass "两条本地 replace + go 1.25.1 + go.sum 4 行 h1 对账"
  else rec G6 gomod_replace_sum fail "go.mod replace / go.sum h1 不符"; fi

  DH=$("$PYTHON" - <<'PYEOF'
import hashlib,base64,pathlib
r=pathlib.Path('go-src/music-lib')
pre='github.com/guohuiyuan/music-lib@v1.1.3-0.20261223113343-cd52402dbd15/'
h=hashlib.sha256()
for f in sorted(p.relative_to(r).as_posix() for p in r.rglob('*') if p.is_file()):
    h.update(f'{hashlib.sha256((r/f).read_bytes()).hexdigest()}  {pre+f}\n'.encode())
print('h1:'+base64.b64encode(h.digest()).decode())
PYEOF
)
  if [ "$DH" = "h1:KLnAK7mRAq+qNNTFu/zYrSVZIZvY6wM1rQ/cTRXnqgw=" ]; then
    rec G6 dirhash_musiclib pass "$DH"
  else rec G6 dirhash_musiclib fail "复算=$DH"; fi

  if [ "$(find go-src -name '*.exe' -o -name '*.so' -o -name '*.dll' -o -name '*.dylib' 2>/dev/null | wc -l)" -eq 0 ]; then
    rec G6 no_binaries pass "源码树无编译产物"
  else rec G6 no_binaries fail "源码树混入编译产物"; fi

  if [ -f scripts/build-go-android.sh ] && bash -n scripts/build-go-android.sh \
     && grep -q 'CGO_ENABLED=0' scripts/build-go-android.sh \
     && grep -q 'GOPROXY=off' scripts/build-go-android.sh \
     && grep -q 'lib/arm64-v8a/libmusic-dl-sidecar.so' scripts/build-go-android.sh \
     && grep -q 'ANDROID_BUILD_OK' scripts/build-go-android.sh; then
    rec G6 build_script pass "离线纯 Go 交叉编译脚本语法与口径齐"
  else rec G6 build_script fail "构建脚本缺项或语法错"; fi

  if [ -f .github/workflows/go-android.yml ] \
     && grep -q "go-version: '1.25.1'" .github/workflows/go-android.yml \
     && grep -q 'ubuntu-latest' .github/workflows/go-android.yml \
     && grep -q 'go-android-elf' .github/workflows/go-android.yml; then
    rec G6 ci_workflow pass "x86_64 runner + Go 1.25.1 + artifact"
  else rec G6 ci_workflow fail "CI workflow 缺项"; fi

  if [ -f S2-GO-V2-DELIVERY.md ] && [ -f docs/version-pins.md ]; then
    rec G6 docs_closure pass "四件套 + version-pins 在树内"
  else rec G6 docs_closure fail "交付说明或钉值表缺失"; fi
  rec G6 cross_compile info "由 CI / 执行端跑 build-go-android.sh，判据 GO_BUILD_EXIT=0 + ELF_MAGIC=7f454c46"
  ;;
*) rec "$L" unknown fail ;;
esac
done

printf '['; (IFS=,; printf '%s' "${RESULTS[*]}"); printf ']\n'
n_fail=$(printf '%s\n' "${RESULTS[@]}" | grep -c '"status":"fail"' || true)
n_pass=$(printf '%s\n' "${RESULTS[@]}" | grep -c '"status":"pass"' || true)
echo "GATE_SUMMARY pass=$n_pass fail=$n_fail skipped+info=$(( ${#RESULTS[@]} - n_pass - n_fail ))" >&2
[ "$n_fail" -eq 0 ]
