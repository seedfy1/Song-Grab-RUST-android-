#!/usr/bin/env bash
# Δ-06 契约单一事实源：从 contracts/feiyu.toml 派生全部生成物。
# 用法: bash scripts/gen-contracts.sh          # 生成
#       bash scripts/gen-contracts.sh --check  # 只比对（gate.sh G1 用），不写文件
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$ROOT/contracts/generated"
CHECK=0
[ "${1:-}" = "--check" ] && CHECK=1

python3 - "$ROOT" "$OUT" "$CHECK" <<'PY'
import json, pathlib, sys, tomllib
root, out, check = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), int(sys.argv[3])
d = tomllib.loads((root/'contracts'/'feiyu.toml').read_text(encoding='utf-8'))
cmds, errs, evs = d['commands'], d['errors'], d['events']
caps, dtos, feats = d['capabilities'], d['dtos'], d['features']

# 1. 双白名单（INV-04）
wl = {
  'schema_version': d['meta']['schema_version'],
  'desktop': sorted(c['name'] for c in cmds if c['scope'] in ('desktop','both')),
  'android': sorted(c['name'] for c in cmds if c['scope'] in ('android','both')),
  'playback': sorted(c['name'] for c in cmds if c['name'].startswith('playback_')),
}
# 2. capabilities（C-06）
capj = {
  'identifier': 'android',
  'description': 'Generated from contracts/feiyu.toml — DO NOT EDIT',
  'permissions': [c['permission'] for c in caps],
  'manifest_permissions': [c['permission'] for c in caps if c['kind']=='manifest'],
  'runtime_permissions': [c['permission'] for c in caps if c['kind']=='runtime'],
}
# 3. 错误码表
ec = ['# 生成物：错误码表（源 contracts/feiyu.toml）','',
      '| code | layer | severity | runbook |','|---|---|---|---|']
for e in errs: ec.append(f"| {e['code']} | {e['layer']} | {e['severity']} | {e['runbook']} |")
# 4. 事件名白名单
en = ['# 生成物：事件名白名单（源 contracts/feiyu.toml）'] + sorted(e['name'] for e in evs)
# 5. TS 声明（C-02 DTO；ts-rs 正式接入前的占位声明）
ts = ['// Generated from contracts/feiyu.toml — DO NOT EDIT','',
      'export interface ContractMeta { schemaVersion: number; buildIdRule: string; }','']
def ftype(f):
    if f.endswith('_ms'): return 'number'
    if f == 'error_code': return 'string | null'
    return 'string'
for t in dtos:
    ts.append(f"export interface {t['name']} {{")
    for f in t['fields']: ts.append(f"  {f}: {ftype(f)};")
    ts += ['}','',]
ts.append('export type FeatureFlag = ' + ' | '.join("'"+x['name']+"'" for x in feats) + ';')
ts.append('')

files = {
  'command_whitelist.json': json.dumps(wl, indent=2, ensure_ascii=False, sort_keys=True)+'\n',
  'capabilities.android.json': json.dumps(capj, indent=2, ensure_ascii=False)+'\n',
  'error_codes.md': '\n'.join(ec)+'\n',
  'event_names.txt': '\n'.join(en)+'\n',
  'bindings/feiyu.ts': '\n'.join(ts)+'\n',
}
# 规范化快照（insta 基线 / G1 漂移检查）
snap = '\n'.join(f'===== {k} =====\n{v}' for k,v in sorted(files.items()))
files['contracts.snap'] = snap

bad = []
for k,v in sorted(files.items()):
    p = out/k
    if check:
        if not p.is_file() or p.read_text(encoding='utf-8') != v: bad.append(k)
    else:
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(v, encoding='utf-8')
if check:
    if bad:
        print('CONTRACT_DRIFT: ' + ', '.join(bad)); sys.exit(1)
    print('CONTRACTS_OK: %d generated artifacts in sync' % len(files))
else:
    print('GENERATED: %d artifacts under contracts/generated/' % len(files))
PY
