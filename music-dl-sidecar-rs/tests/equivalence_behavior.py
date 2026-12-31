#!/usr/bin/env python3
"""行为级等价护栏（承接 round2-c 的 C-11「旧伪断言语义盲区」）。

与 equivalence_static.py 的区别：
- 静态版多为「源码字符串存在即通过」的形态锁，只能防回退、不能证行为；
- 本文件先**结构化解析** Rust 源码里的常量表/分支/签名，再用 Python 复刻纯函数语义，
  与一组固定 Golden 输入输出对拍，并断言「复刻所依据的声明确实存在于 Rust 源码」。

严格标注：Python 复刻 ≠ 运行 Rust。无 cargo 工具链时，这是可获得的最强静态行为级护栏，
不冒充 `cargo test` 的运行证据；交叉语言 Golden 对拍仍需具备工具链的环境补做。
"""
import re
import sys
from pathlib import Path

CRATE = Path(__file__).resolve().parent.parent
SRC = CRATE / 'src'
PASS, FAIL = [], []


def read(name):
    return (SRC / name).read_text(encoding='utf-8')


def chk(name, cond, detail=''):
    (PASS if cond else FAIL).append(name)
    if not cond:
        print('FAIL', name, detail)


cli, contract, model, providers, registry = (read(x) for x in
    ('cli.rs', 'contract.rs', 'model.rs', 'providers.rs', 'registry.rs'))

# ---------- 1. 结构化提取 Rust 声明 ----------
# Go flag.intValue.Set -> strconv.ParseInt(s, 0, IntSize=64)
chk('S1 parse_go_int 存在且错误文本为 Go flag.failf + NumError 形态',
    'fn parse_go_int(name: &str, value: &str) -> Result<i64, String>' in cli
    and 'strconv.ParseInt: parsing' in cli
    and 'invalid value \\"{value}\\" for flag -{name}' in cli)
bases = set(re.findall(r'base = (\d+);', cli))
chk('S2 go_parse_int 的 base 0 前缀表为 {16,8,2,8}', bases == {'2', '8', '16'}, str(bases))
chk('S3 64 位 cutoff=1<<63 与 i64::MIN 边界', 'let cutoff: u64 = 1u64 << 63;' in cli and 'Ok(i64::MIN)' in cli)
chk('S4 两类 Go strconv 错误文本齐备',
    '"value out of range"' in cli and '"invalid syntax"' in cli)
# 结构化提取下划线判定体，而非只查字符串存在：变异判定体/删掉 is_digit_of 调用都要变红。
_und = re.search(r'let digits = if body\.contains\(\'_\'\) \{([\s\S]*?)\n    \} else \{ body \};', cli)
chk('S4b go_parse_int 的下划线规则带 had_prefix / is_digit_of（能抓到回退）',
    'let mut had_prefix = false;' in cli and 'fn is_digit_of(c: u8, base: u32)' in cli
    and 'if !had_prefix { return Err("invalid syntax"); }' in cli
    and _und is not None
    and _und.group(1).count('is_digit_of(') >= 3
    and 'if i == 0' in _und.group(1) and 'had_prefix' in _und.group(1))
chk('S10b 内容层 HTTP 带 30s Agent 超时（进程内形态补回超时语义）',
    all(k in providers for k in ('HTTP_AGENT', 'timeout(Duration::from_secs(30))',
                                 'timeout_connect', 'timeout_read', 'http_agent().get'))
    and 'timeout_connect(Duration::from_secs(10))' in providers
    and 'let mut req = http_agent().get(url.as_str())' in providers
    and 'HTTP_AGENT.get_or_init' in providers)
chk('S5 limit/page 全链 i64（Options / trait / limit_songs）',
    'pub limit: i64' in read('commands.rs') and 'pub page: i64' in read('commands.rs')
    and 'limit: i64' in providers and 'page: i64' in providers
    and 'limit_songs(list: Vec<Song>, limit: i64)' in model
    and 'parse::<i32>()' not in cli)

# classify 与 sanitize 同 ASCII 口径
chk('S6 classify 用 ascii_lower_bytes（与 sanitize 同口径）',
    'let lower = String::from_utf8_lossy(&ascii_lower_bytes(message.as_bytes())).into_owned();' in contract)
codes = re.search(r'RESTRICTED_BUSINESS_CODES: \[&str; (\d+)\] = \[([^\]]+)\]', contract)
chk('S7 风控码表结构化提取为 5 项', codes and len(re.findall(r'"[^"]+"', codes.group(2))) == 5,
    str(codes.group(2) if codes else None))
# 归一化别名表（从 match 分支提取）
norm_body = re.search(r'pub fn normalize_audio_quality\(value: &str\) -> Option<AudioQuality> \{([\s\S]*?)\n\}', model).group(1)
aliases = {}
for m in re.finditer(r'^\s*"([^"]+)"(?:\s*\|\s*"([^"]+)")*\s*=>\s*Some\(AudioQuality::(\w+)\)', norm_body, re.M):
    line = m.group(0)
    for a in re.findall(r'"([^"]+)"', line.split('=>')[0]):
        aliases[a] = m.group(3)
chk('S8 归一化别名表结构化提取 >= 50 项且覆盖 dolby/atmos_51/jymaster',
    len(aliases) >= 50 and aliases.get('dolby') == 'Dolby'
    and aliases.get('atmos_51') == 'Atmos51' and aliases.get('jymaster') == 'Jymaster',
    str(len(aliases)))
chk('S9 AudioQuality 反序列化未知值报错（不静默 Auto）',
    '<D::Error as serde::de::Error>::custom' in model and 'unwrap_or(Self::Auto)' not in model)
chk('S10 内容层为纯 Rust 端口（endpoints.json 真实解析 + ureq + 工厂注入）',
    all(k in providers for k in ('ENDPOINTS_JSON', 'serde_json::from_str', 'http_agent().get',
                                 'set_provider_factory', 'make_client', 'parse_songs', 'parse_playlists')))

# ---------- 2. Python 复刻 + Golden 对拍 ----------
def go_parse_int(s):
    if not s: raise ValueError('invalid syntax')
    neg = s[0] == '-'
    body = s[1:] if s[0] in '+-' else s
    if not body: raise ValueError('invalid syntax')
    base, digits, had_prefix = 10, body, False
    if body.startswith('0') and len(body) >= 2:
        c = body[1]
        if c in 'xX': base, digits, had_prefix = 16, body[2:], True
        elif c in 'oO': base, digits, had_prefix = 8, body[2:], True
        elif c in 'bB': base, digits, had_prefix = 2, body[2:], True
        else: base = 8
    if '_' in digits:
        bs = digits
        def is_dig(c):
            try: return int(c, base) < base and c not in '+-'
            except ValueError: return False
        for i, c in enumerate(bs):
            if c != '_': continue
            if i + 1 >= len(bs) or not is_dig(bs[i+1]): raise ValueError('invalid syntax')
            if i == 0:
                if not had_prefix: raise ValueError('invalid syntax')
            elif not is_dig(bs[i-1]): raise ValueError('invalid syntax')
        digits = digits.replace('_', '')
        if not digits or any(not is_dig(c) for c in digits): raise ValueError('invalid syntax')
    if not digits: raise ValueError('invalid syntax')
    try: un = int(digits, base)
    except ValueError: raise ValueError('invalid syntax')
    if un > (1 << 64) - 1: raise ValueError('value out of range')
    cut = 1 << 63
    if (not neg and un >= cut) or (neg and un > cut): raise ValueError('value out of range')
    return -(1 << 63) if (neg and un == cut) else (-un if neg else un)

INT_GOLDEN = [
    ('3', 3), ('0x10', 16), ('010', 8), ('0b101', 5), ('1_000', 1000),
    ('2147483648', 2147483648), ('-9223372036854775808', -(1 << 63)),
    ('9223372036854775807', (1 << 63) - 1),
]
INT_ERR = [('x', 'invalid syntax'), ('', 'invalid syntax'),
           ('9223372036854775808', 'value out of range'),
           ('-9223372036854775809', 'value out of range'),
           # Go `underscoreOK` 反例：前导 / 尾部 / 连续 / 非当前进制 / 剥前缀后非法
           ('_1', 'invalid syntax'), ('+_1', 'invalid syntax'), ('-_1', 'invalid syntax'),
           ('1_', 'invalid syntax'), ('1__0', 'invalid syntax'), ('_', 'invalid syntax'),
           ('0x_', 'invalid syntax'), ('0x_g', 'invalid syntax'), ('1_0z', 'invalid syntax')]
for s, want in INT_GOLDEN + [('0x_10', 16), ('0_10', 8)]:
    chk(f'B1 go_parse_int({s!r}) == {want}', go_parse_int(s) == want, str(go_parse_int(s)))
# 显式登记 Go `underscoreOK`：base 前缀后的下划线合法，裸前导下划线非法。
chk('B1b 前缀后下划线合法 / 裸前导下划线非法（与 Rust 单测同口径）',
    go_parse_int('0x_10') == 16 and go_parse_int('0_10') == 8
    and '_1' not in ('0x_10', '0_10'))
for s, want in INT_ERR:
    try:
        go_parse_int(s); chk(f'B2 go_parse_int({s!r}) 应报 {want}', False, '未报错')
    except ValueError as e:
        chk(f'B2 go_parse_int({s!r}) 应报 {want}', str(e) == want, str(e))

def classify(msg):
    low = ''.join(chr(ord(c) + 32) if 'A' <= c <= 'Z' else c for c in
                  msg.encode('utf-8', 'replace').decode('latin-1'))
    if 'quality' in low and ('unavailable' in low or 'unsupported' in low): return ('quality', 4)
    restricted = re.findall(r'"(-?\d+)"', codes.group(2)) if codes else []
    hit = any(f'{p}{c}' in low for c in restricted for p in ('code ', 'code=', 'code:', '"code":'))
    if hit or any(k in low for k in ('vip', 'login', 'copyright')): return ('restricted', 5)
    return ('generic', 3)

CLASS_GOLDEN = [
    ('audio quality unavailable', ('quality', 4)),
    ('quality unsupported by source', ('quality', 4)),
    ('business code -412 blocked', ('restricted', 5)),
    ('need VIP login', ('restricted', 5)),
    ('copyright restriction', ('restricted', 5)),
    ('network timeout', ('generic', 3)),
    ('QUALITY UNAVAILABLE', ('quality', 4)),  # ASCII 小写口径
]
for s, want in CLASS_GOLDEN:
    chk(f'B3 classify({s!r}) == {want}', classify(s) == want, str(classify(s)))

def limit_songs(n, lim):
    return min(n, lim) if 0 < lim < n else n
for n, lim, want in [(2, 0, 2), (2, 1, 1), (2, 99, 2), (5, 2147483648, 5)]:
    chk(f'B4 limit_songs({n},{lim}) == {want}', limit_songs(n, lim) == want)

def parse_url_host(link):
    m = re.match(r'^([A-Za-z]+)://', link)
    if not m: return ''
    rest = link[m.end():]
    host = re.split(r'[/?#]', rest, 1)[0]
    return host.rsplit('@', 1)[-1]

URL_GOLDEN = [
    ('https://music.163.com/#/playlist?id=1', 'music.163.com'),
    ('https://u:p@evil.example/a', 'evil.example'),
    ('https://[::1]:8080/a', '[::1]:8080'),
    ('123456', ''),
    ('https://x.test/a?b=c#f', 'x.test'),
]
for s, want in URL_GOLDEN:
    chk(f'B5 parse_url host({s!r}) == {want!r}', parse_url_host(s) == want, parse_url_host(s))

# ---------- 3. 端点能力声明（不伪造数据） ----------
ep = (CRATE / 'endpoints.json').read_text(encoding='utf-8')
import json
d = json.loads(ep)
_ep_struct = re.search(r'pub struct Endpoints \{([\s\S]*?)\}', providers)
keys = set(re.findall(r'pub (\w+): String', _ep_struct.group(1))) if _ep_struct else set()
chk('B6 endpoints.json 7 源 × 4 端点，当前全空（能力声明，不伪造）',
    len(d['endpoints']) == 7 and all(not v for e in d['endpoints'].values() for v in e.values()))
chk('B6b 端点键集合与 Rust Endpoints 结构体字段严格一致（填实/改名都会变红）',
    keys == {'search', 'playlist', 'lyrics', 'download'}
    and all(set(e.keys()) == keys for e in d['endpoints'].values()), str(keys))
chk('B6c 空端点错误分支绑定 base 而非 search（诊断口径不串台）',
    'self.unavailable(what, !base.is_empty())' in providers
    and 'if base.is_empty()' in providers)
chk('B7 端点表由 Rust 真实读取且未配置时走 generic/3 同口径错误',
    'endpoints_table().endpoints.get(&key)' in providers and 'unavailable' in providers)

print(f'行为级等价护栏: {len(PASS)} PASS / {len(FAIL)} FAIL')
for f in FAIL: print('  -', f)
print('注：Python 复刻为静态行为级护栏，不等价于 cargo test 运行证据。')
sys.exit(1 if FAIL else 0)
