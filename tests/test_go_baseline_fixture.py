#!/usr/bin/env python3
"""Go 冻结基线 fixture 的完整性 / 可复现 / 无残留校验。

依据：Golden Master（更新须受审）、Pact 契约重放、Bazel Hermeticity（声明输入 + 哈希）、
SLSA v1.1 resolvedDependencies（URI + digest）。
"""
import hashlib, json, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FX = ROOT / 'fixtures/go_baseline.json'
PASS, FAILS = [], []
def chk(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS ' if cond else 'FAIL ') + name + (' ' + str(detail) if not cond and detail else ''))

d = json.loads(FX.read_text(encoding='utf-8'))
files, digests, facts = d['files'], d['digests'], d['facts']
sha = lambda s: hashlib.sha256(s.encode('utf-8')).hexdigest()

chk('F01 schema 与来源标注', d['schema'] == 'songgrab.go-baseline/v1' and 'music-lib' in d['upstream'])
chk('F02 21 条目 / 11 Go 文件',
    len(files) == 21 and d['file_count'] == 21 and d['go_file_count'] == 11
    and len([k for k in files if k.endswith('.go')]) == 11)
chk('F03 每条目 SHA-256 与声明一致（不可静默篡改）',
    set(digests) == set(files) and all(sha(v) == digests[k] for k, v in files.items()))
chk('F04 拼接摘要可复现', sha(''.join(f'{k}\0{files[k]}' for k in sorted(files))) == d['concat_sha256'])
chk('F05 resolvedDependencies 与 digests 一一对应',
    len(d['resolved_dependencies']) == len(digests)
    and all(x['digest']['sha256'] == digests[x['name']] for x in d['resolved_dependencies']))

# facts 必须能从冻结文本重新抽取（防止事实源与文本分叉）
cmd = files['cmd/music-dl-sidecar/commands.go']
contract = files['internal/contract/contract.go']
reg = files['internal/registry/registry.go']
qual = files['internal/registry/quality.go']
rules = files['internal/linkrules/rules.go']
ss = files['cmd/music-dl-sidecar/search_server.go']
main = files['cmd/music-dl-sidecar/main.go']
chk('F06 24 命令事实与冻结文本一致',
    facts['commands'] == re.findall(r'"([a-z-]+)"', re.search(r'var commands = \[\]string\{([\s\S]*?)\}', cmd).group(1))
    and len(facts['commands']) == 24)
chk('F07 退出码/错误码常量与冻结文本一致',
    facts['exit_constants'] == {n: int(v) for n, v in re.findall(r'(Exit\w+)\s*=\s*(\d+)', contract)}
    and facts['code_constants'] == {n: v for n, v in re.findall(r'(Code\w+)\s*=\s*"([^"]+)"', contract)})
chk('F08 共享码表与冻结文本一致',
    facts['exit_codes_table'] == json.loads(files['internal/contract/exit_codes.json'])
    and len(facts['exit_codes_table']['codes']) == 6)
chk('F09 7 源 / 5 扫码源与冻结文本一致',
    facts['sources'] == re.findall(r'"([a-z_]+)":\s+define\(', reg)
    and set(facts['qr_sources']) == {x[0] for x in re.findall(r'"([a-z_]+)":\s+\{(\w+)\.(\w+),\s+(\w+)\.(\w+)\}', reg)})
chk('F10 音质 7 函数与链接 17 模式 / Evidence / Note 与冻结文本一致',
    all(f in qual for f in facts['quality_functions']) and len(facts['quality_functions']) == 7
    and facts['link_patterns'] == re.findall(r'rx\(`([^`]*)`\)', rules)
    and facts['link_evidence'] == re.findall(r'Evidence:\s*"((?:[^"\\]|\\.)*)"', rules)
    and facts['link_notes'] == re.findall(r'Note:\s*"((?:[^"\\]|\\.)*)"', rules))
chk('F11 search-server / cookie / 信封契约串与冻结文本一致',
    all(f in ss for f in facts['search_server_strings'])
    and all(f in main for f in facts['cookie_strings'])
    and all(f in contract for f in facts['contract_strings']))

# 删除替换的反向锁
chk('F12 原 Go 目录已删除', not (ROOT / 'music-dl-sidecar').exists())
chk('F13 包内无任何 .go 文件（Go 占有率归零）',
    not list(ROOT.rglob('*.go')) and not list(ROOT.rglob('go.mod')) and not list(ROOT.rglob('go.sum')))
chk('F14 说明文档与 fixture 均在包内',
    (ROOT / 'docs/Go基线删除替换说明.md').is_file() and FX.is_file())
chk('F15 交付校验入口识别 fixture 与无 Go 残留',
    all(x in (ROOT / 'tests/verify_release.py').read_text(encoding='utf-8')
        for x in ('fixtures/go_baseline.json', 'no_go', '.go')))

print('-' * 60)
print(f'基线 fixture 校验: {len(PASS)} PASS / {len(FAILS)} FAIL')
for f in FAILS: print('  -', f)
sys.exit(1 if FAILS else 0)
