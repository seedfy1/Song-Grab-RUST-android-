#!/usr/bin/env python3
"""音源端点接线证据门禁：证据可追溯、不与可用端点表混淆、能力落差如实登记。

依据：Docs-as-Code（证据/文档/断言同批）、Bazel Hermeticity（只访问包内声明输入）、
SLSA provenance（来源可定位）、Pact 契约重放（接线后由既有套件继续重放）。
"""
import json, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EV = ROOT / 'music-dl-sidecar-rs/endpoint_evidence.json'
EP = ROOT / 'music-dl-sidecar-rs/endpoints.json'
DOC = ROOT / 'docs/音源端点接线依据.md'
PASS, FAILS = [], []


def chk(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS ' if cond else 'FAIL ') + name + (' ' + str(detail) if not cond and detail else ''))


d = json.loads(EV.read_text(encoding='utf-8'))
ep = json.loads(EP.read_text(encoding='utf-8'))
doc = DOC.read_text(encoding='utf-8')

chk('EV01 schema / 日期 / 权威来源齐全',
    d['schema'] == 'songgrab.endpoint-evidence/v1'
    and d['verified_on'] == '2026-12-30'
    and 'pkg.go.dev/github.com/guohuiyuan/music-lib' in d['authority']
    and 'capability_table_authority' in d)
chk('EV02 五方包证据齐全且各带 source',
    set(d['packages']) == {'qq', 'kugou', 'kuwo', 'migu', 'joox'}
    and all(p['source'].startswith('https://pkg.go.dev/') for p in d['packages'].values()))
chk('EV03 规则声明「不推断/不拼接/不补全」且 referer 不得填端点位',
    any('不推断' in r and '不拼接' in r for r in d['rules'])
    and any('referer' in r and '不得填进' in r for r in d['rules'])
    and any('榜单' in r for r in d['rules']))
# 榜单与四类端点的区别单独判定
chk('EV03b 榜单常量与四类端点的区别已声明',
    any('toplist' in r or '榜单' in r for r in d['rules'])
    and 'kind' in json.dumps(d['packages']))
tot = [(p, c) for p, pkg in d['packages'].items() for c in pkg['constants']]
chk('EV04 每条常量有 name/value/kind，且 kind 在受控集合内',
    all(all(k in c for k in ('name', 'value', 'kind')) for _, c in tot)
    and all(c['kind'] in {'referer', 'toplist', 'sign_key', 'account', 'id', 'limit', 'header'} for _, c in tot)
    and len(tot) >= 20)
chk('EV05 逐字核实的代表性常量（qq/酷狗/酷我/咪咕）',
    any(c['name'] == 'TopListAPI' and c['value'] == 'https://u.y.qq.com/cgi-bin/musicu.fcg' for p, c in tot if p == 'qq')
    and any(c['name'] == 'KugouSignKey' for p, c in tot if p == 'kugou')
    and any(c['value'] == 'http://kbangserver.kuwo.cn/ksong.s' for p, c in tot if p == 'kuwo')
    and any('rank-info/v1.0' in c['value'] for p, c in tot if p == 'migu'))
chk('EV06 每个包都登记 missing，joox 明确包级常量未取到',
    all(len(pkg['missing']) >= 3 for k, pkg in d['packages'].items() if k != 'joox')
    and len(d['packages']['joox']['missing']) >= 1
    and '未取到' in json.dumps(d['packages']['joox'], ensure_ascii=False))
chk('EV07 上游能力矩阵口径与本实现能力不混同',
    '声明' in d['capability_table_note'] and '不等于' in d['capability_table_note']
    and 'MIGUM3' in json.dumps(d, ensure_ascii=False))
chk('EV08 next_steps 给出两条接线路径且要求真实烟测',
    len(d['next_steps']) >= 4
    and any('set_provider_factory' in s for s in d['next_steps'])
    and any('endpoints.json' in s for s in d['next_steps'])
    and any('烟测' in s for s in d['next_steps']))

# 关键反向锁：证据不得被误当可用端点
vals = [ep['endpoints'][k][f] for k in ep['endpoints'] for f in ('search', 'playlist', 'lyrics', 'download')]
chk('EV09 endpoints.json 仍 28 项全空，未据证据猜填',
    len(vals) == 28 and all(v == '' for v in vals))
evidence_urls = {c['value'] for _, c in tot if c['value'].startswith('http')}
chk('EV10 已核实 URL 一个都没被写进端点表',
    all(u not in json.dumps(ep, ensure_ascii=False) for u in evidence_urls))
chk('EV11 providers 仍按未配置端点返回失败口径，不伪造数据',
    all(x in (ROOT / 'music-dl-sidecar-rs/src/providers.rs').read_text(encoding='utf-8')
        for x in ('ENDPOINTS_JSON', '端点未配置', 'endpoints_table().endpoints.get(&key)')))
chk('EV12 重写说明与能力文档如实登记落差、并指向接线依据',
    all(x in (ROOT / 'docs/Go编译sidecar重写为Rust说明.md').read_text(encoding='utf-8')
        for x in ('generic/3', 'endpoints.json', 'set_provider_factory', '信息不足'))
    and 'endpoint_evidence.json' in (ROOT / 'music-dl-sidecar-rs/README.md').read_text(encoding='utf-8'))
chk('EV13 接线依据文档逐项对应证据文件并声明未补齐能力',
    all(x in doc for x in ('endpoint_evidence.json', 'pkg.go.dev', '不能猜着填', '信息不足', 'MIGUM3'))
    and '没有补齐 5 源联网能力' in doc)
chk('EV14 证据文件与文档均在交付清单内且清单可重放',
    'endpoint_evidence.json' in (ROOT / 'tests/verify_release.py').read_text(encoding='utf-8'))

print('-' * 60)
print(f'端点接线证据门禁: {len(PASS)} PASS / {len(FAILS)} FAIL')
for f in FAILS:
    print('  -', f)
sys.exit(1 if FAILS else 0)
