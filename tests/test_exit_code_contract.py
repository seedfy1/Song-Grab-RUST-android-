#!/usr/bin/env python3
"""退出码契约测试：在 CI 重放 Go/Rust 两侧对共享码表的声明（Pact 式生产方验证）。

依据：
- Exit-code taxonomy ADR：每个可产生的退出码声明为代码里的数据，至少一个测试
  断言真实退出与声明一致；**散文文档不可接受**。
- RFC 9457：类型化 `code` 才是问题类型主标识，退出码只表进程状态。
- Pact Docs：消费方契约由生产方在 CI 重放验证，失败阻断；can-i-deploy 为部署前门禁。
- Bazel Hermeticity：不依赖本机绝对路径/本机工具，输入全部来自包内已声明文件。

检验五方：`fixtures/go_baseline.json` 内的 exit_codes.json（事实源）、contract.go、
l0/error.rs、docs/CONTRACT.md 第 3 节、l4/fallback.rs 分支。Go 侧条目为冻结基线文本，
由 `test_go_baseline_fixture.py` 校验其 SHA-256 与结构化事实。
"""
import json, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ok = fail = 0


def chk(name, cond, detail=''):
    global ok, fail
    if cond:
        ok += 1
        print(f'PASS {name}')
    else:
        fail += 1
        print(f'FAIL {name} {detail}')


def read(p):
    return (ROOT / p).read_text(encoding='utf-8')


_FIXTURE = json.loads(read('fixtures/go_baseline.json'))
def fx(rel):
    """冻结基线内条目文本（Pact 式契约重放）。"""
    return _FIXTURE['files'][rel]


# ---- 1. 事实源 ----
table = json.loads(fx('internal/contract/exit_codes.json'))
codes = {int(c['exit']): c['code'] for c in table['codes']}
expected = {0: 'ok', 2: 'usage', 3: 'generic', 4: 'quality_unavailable',
            5: 'restricted', 6: 'unsupported'}
chk('X1 共享码表版本与完整性', table['version'] == 1 and codes == expected, str(codes))
chk('X2 每个码都有 go_const / meaning / fallback',
    all(all(k in c for k in ('exit', 'code', 'go_const', 'meaning', 'fallback'))
        for c in table['codes']))

# ---- 2. Go 生产方声明 ----
go = fx('internal/contract/contract.go')
go_exits = {name: int(v) for name, v in re.findall(r'(Exit\w+)\s*=\s*(\d+)', go)}
go_codes = {name: v for name, v in re.findall(r'(Code\w+)\s*=\s*"([^"]+)"', go)}
const_to_code = {'ExitOK': 'CodeOK', 'ExitUsage': 'CodeUsage', 'ExitGeneric': 'CodeGeneric',
                 'ExitQuality': 'CodeQuality', 'ExitRestricted': 'CodeRestricted',
                 'ExitUnsupported': 'CodeUnsupported'}
chk('X3 Go Exit* 常量与事实源逐码一致',
    all(go_exits.get(c['go_const']) == c['exit'] for c in table['codes']), str(go_exits))
for c in table['codes']:
    if c['code'] == 'ok':
        continue
    gname = const_to_code[c['go_const']]
    chk(f'X4 Go {gname} == {c["code"]}', go_codes.get(gname) == c['code'],
        f'实际 {go_codes.get(gname)}')
chk('X5 Go Classify 关键词口径与 4/5 一致',
    'quality' in go and 'unavailable' in go and 'ExitQuality' in go
    and '-460' in go and 'ExitRestricted' in go)

# ---- 3. Rust 消费方码表 ----
rust = read('src-tauri/src/l0/error.rs')
block = rust.split('pub const SIDECAR_SEMANTICS')[1].split('];')[0]
pairs = [(int(a), b) for a, b in re.findall(r'\(\s*(\d+)\s*,\s*"([^"]+)"\s*\)', block)]
chk('X6 Rust SIDECAR_SEMANTICS 与事实源逐字一致',
    dict(pairs) == expected, str(dict(pairs)))
label_fn = rust.split('pub fn sidecar_label')[1].split('}\n')[0]
chk('X7 Rust sidecar_label 走共享表且无 unwrap/expect',
    'for (exit, semantic) in SIDECAR_SEMANTICS' in label_fn
    and 'unwrap(' not in label_fn and 'expect(' not in label_fn)
chk('X8 Rust 逐码断言真实映射与声明一致（ADR 测试要求）',
    'fn sidecar_codes_map_to_declared_semantics' in rust and 'SIDECAR_SEMANTICS.len()' in rust)
chk('X8b failure.rs 分类与测试按共享码表',
    all(s in read('src-tauri/src/l3/failure.rs') for s in
        ('FailureKind::Unsupported', 'FailureKind::Usage', 'FailureKind::Generic',
         'fn every_declared_sidecar_code_is_classified')))

# ---- 4. 契约文档表格 ----
doc = fx('docs/CONTRACT.md')
rows = {int(a): b for a, b in re.findall(r'^\|\s*(\d+)\s*\|\s*`([^`]+)`\s*\|', doc, re.M)}
chk('X9 CONTRACT.md 第 3 节表格与事实源一致',
    rows == {k: v for k, v in expected.items() if k != 0}, str(rows))
chk('X9b 文档 0 行标注为无 code', '| 0 | — | 成功 |' in doc)
chk('X10 文档指向机器可读事实源与 CI 重放',
    'exit_codes.json' in doc and 'test_exit_code_contract.py' in doc)

# ---- 5. 回退决策与语义一致 ----
fb = read('src-tauri/src/l4/fallback.rs')
decisions = dict(re.findall(r'ErrorCode::Sidecar \{ code: (\d+) \}.*?FallbackDecision::(\w+)',
                            fb, re.S))
merged = re.search(r'ErrorCode::Sidecar \{ code: 4 \}.*?FallbackDecision::(\w+)', fb, re.S)
declared = {str(c['exit']): c['fallback'] for c in table['codes'] if c['fallback'] != '—'}
for code in ('2', '3'):
    chk(f'X11 fallback 分支 {code} 与事实源一致',
        decisions.get(code) == declared[code], f'{decisions.get(code)} vs {declared[code]}')
chk('X12 fallback 4/5 合并分支上抛', bool(merged) and merged.group(1) == 'Propagate')
chk('X13 fallback 兜底分支覆盖 6 与未知码',
    'ErrorCode::Sidecar { .. } => FallbackDecision::Propagate' in fb)
chk('X14 fallback 逐码断言与事实源一致（ADR 测试要求）',
    'fn declared_sidecar_codes_match_fallback_decisions' in fb and '(6, FallbackDecision::Propagate)' in fb)

# ---- 6. 源数量口径（Docs-as-Code：改行为同 PR 改文档/注释）----
chk('X15 CONTRACT.md 音源数为 7', '7 个音源' in doc)
chk('X16 commands.rs sidecar 源数注释为 5',
    '其余 5 个 sidecar 音源' in read('src-tauri/src/l5/commands.rs'))

print(f'\n合计 {ok} PASS / {fail} FAIL')
sys.exit(1 if fail else 0)
