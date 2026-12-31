#!/usr/bin/env python3
"""编译期门禁与口径防回退断言。

背景：Cargo feature 缺失会让 cargo test / clippy / doc 全部 exit 101；
lofty 0.26 API 与 clippy 断言形态曾「上一轮修好、本包又退回旧版」；
放行页数字也多次漂移。本套件把这些点从「靠人记得」变成机器可执行检查。

依据：
- tauri-build manifest::check / check_features：配置推出的 CLI 托管 feature 与
  Cargo.toml 里 tauri 依赖 features 数组做字面差集，只看
  macos-private-api / protocol-asset / isolation；assetProtocol.enable=true → protocol-asset。
- docs.rs/lofty/tag/trait.Accessor.html：title/artist/album → Option<Cow<'_, str>>。
- docs.rs/lofty/file/trait.TaggedFileExt.html：file_type() → FileType（FileProperties 无此方法）。
- clippy::assertions_on_constants：官方建议 const { assert!(..) }（issue #12847 已修复 const 断言误报）。
- clippy::bool_assert_comparison：assert_eq!(Value, true/false) 会触发（clippy#7548 误报）。
"""
import re
import sys
from pathlib import Path

# SG_BUILD_GATE_ROOT 指向变异副本目录，用于注入回归自敏感性验证（不改产品文件）
import os
_APP = Path(os.environ.get('SG_BUILD_GATE_ROOT') or Path(__file__).resolve().parent.parent)
TESTS = _APP / 'tests'
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def rd(p):
    return (Path(p) if Path(p).is_absolute() else _APP / p).read_text(encoding='utf-8')


def main():
    cargo = rd('src-tauri/Cargo.toml')
    conf = rd('src-tauri/tauri.conf.json')
    local = rd('src-tauri/src/l1/local_library.rs')
    desktop = rd('src-tauri/src/l5/desktop_commands.rs')
    outcome = rd('src-tauri/src/l5/outcome.rs')
    proxy = rd('src-tauri/src/l1/stream_proxy.rs')
    html = rd('src/index.html')
    checklist = rd('docs/交付校验.md')
    visual_py = rd('tests/test_visual_behavior.py')
    desktop_py = rd('tests/test_desktop_behavior.py')

    # ---- G1 致命：Cargo feature ↔ tauri.conf.json 配置联动 ----
    dep = re.search(r'^tauri\s*=\s*\{[^}]*features\s*=\s*\[([^\]]*)\]', cargo, re.M)
    feats = re.findall(r'"([^"]+)"', dep.group(1)) if dep else []
    asset_enabled = bool(re.search(r'"assetProtocol"\s*:\s*\{[^}]*"enable"\s*:\s*true', conf, re.S))
    check('G1 assetProtocol.enable=true 时 tauri 依赖字面带 protocol-asset',
          (not asset_enabled) or ('protocol-asset' in feats), [asset_enabled, feats])
    check('G2 tray-icon feature 未被误删', 'tray-icon' in feats, feats)
    check('G3 Cargo.toml 注明 check_features 只认依赖上的字面 features',
          'check_features' in cargo and 'protocol-asset' in cargo)
    import json
    cfg = json.loads(conf)
    check('G4 assetProtocol scope 非空且启用', asset_enabled and
          bool(cfg['app']['security']['assetProtocol'].get('scope')),
          cfg['app']['security']['assetProtocol'])

    # ---- G5 lofty 0.26 API ----
    check('G5 lofty 版本锁 0.26 且导入 Accessor / TaggedFileExt',
          re.search(r'^lofty\s*=\s*"0\.26"', cargo, re.M) is not None
          and 'use lofty::tag::Accessor;' in local
          and 'use lofty::file::{AudioFile, TaggedFileExt};' in local)
    check('G6 无 Accessor 的 unwrap_or("") 旧写法（Option<Cow<str>> 不匹配）',
          't.title().unwrap_or("")' not in local and 't.artist().unwrap_or("")' not in local
          and 't.album().unwrap_or("")' not in local
          and local.count('.map(|v| v.into_owned()).unwrap_or_default()') == 3)
    check('G7 无 props.file_type()，改用 TaggedFileExt::file_type()',
          'props.file_type()' not in local and 'format: format!("{:?}", tagged.file_type())' in local)
    check('G8 本地标签写入回读校验仍在（trim 比较）',
          'after.title.trim() != title.trim()' in local)

    # ---- G9 clippy 形态 ----
    clean = local + desktop
    # 只数真实代码行，注释里出现的 `const { assert!(..) };` 字样不计入
    const_lines = lambda t: [l for l in t.split('\n')
                             if l.strip().startswith('const { assert!(') and not l.strip().startswith('//')]
    check('G9 常量断言全部为 const { assert!(..) } 形态',
          len(const_lines(local)) == 2 and len(const_lines(desktop)) == 2
          and len(const_lines(proxy)) >= 6, [len(const_lines(local)), len(const_lines(desktop)), len(const_lines(proxy))])
    check('G10 全仓无运行时裸常量断言（clippy::assertions_on_constants）',
          not re.search(r'^\s*assert!\((?:MINI_W|MAX_FILES|MAX_DEPTH|LYRIC_W)', clean, re.M))
    bool_cmp = re.findall(r'assert_eq!\([^,]+,\s*(?:true|false)\)', outcome)
    check('G11 无 assert_eq!(Value, bool)（clippy::bool_assert_comparison）',
          not bool_cmp and outcome.count('.as_bool(), Some(') == 3, bool_cmp)
    check('G12 clippy.toml 测试豁免 unwrap/expect 仍在',
          'allow-unwrap-in-tests = true' in rd('src-tauri/clippy.toml')
          and 'unwrap_used = "deny"' in cargo)

    # ---- G13 口径：放行页数字必须由源码实时重算 ----
    syms = re.findall(r'<symbol[^>]*id="([^"]+)"', html)
    btns = re.findall(r'<button[^>]*class="[^"]*sg-ico-btn[^"]*"', html)
    map_rows = [l for l in rd('docs/icon-button-map.txt').strip().split('\n') if l.strip()]
    py_suites = sorted((TESTS).glob('test_*.py'))
    cjs = sorted((TESTS).glob('*.cjs'))
    m_groups = re.findall(r"\('(M\d+)_", desktop_py)
    i_groups = re.findall(r"\('(I\d+)_", visual_py) + ['I6']  # I6 走 HTML 变异独立路径
    # 精确从「现行口径」段抽取数字，不用 '38' in 全文件这种会被别处命中放过的弱检查
    current_para = checklist.split('现行口径', 1)[-1].split('\n\n', 1)[0]
    m_sym = re.search(r'\*\*(\d+)\*\* 个 SVG symbol', current_para)
    m_btn = re.search(r'\*\*(\d+)\*\* 个图形按钮', current_para)
    m_map = re.search(r'`docs/icon-button-map\.txt` \*\*(\d+)\*\* 行', current_para)
    check('G13 放行页 symbol / 按钮 / 映射表数字与源码一致',
          bool(m_sym and m_btn and m_map)
          and int(m_sym.group(1)) == len(syms) == 38
          and int(m_btn.group(1)) == len(btns) == 59
          and int(m_map.group(1)) == len(map_rows) == 59,
          [m_sym and m_sym.group(1), m_btn and m_btn.group(1), m_map and m_map.group(1),
           len(syms), len(btns), len(map_rows)])
    # 精确抽数，不用「'24' in 全文件」这类会被别处命中放过的弱检查
    m_suite = re.search(r'\*\*(\d+) 套 Python 断言套件\*\*', current_para)
    m_node = re.search(r'\*\*(\d+) 个 Node 验证器\*\*', current_para)
    check('G14 放行页断言套件 / Node 验证器口径与文件数一致',
          bool(m_suite and m_node)
          and int(m_suite.group(1)) == len(py_suites)
          and int(m_node.group(1)) == len(cjs),
          [m_suite and m_suite.group(1), m_node and m_node.group(1), len(py_suites), len(cjs)])
    s_groups = re.findall(r"\('(S\d+)_", rd('tests/verify_viz_master_sensitivity.py'))
    c_groups = re.findall(r"\('(C\d+)_", rd('tests/verify_compact_removal_sensitivity.py'))
    n_groups = re.findall(r"\('(N\d+)_", rd('tests/verify_native_embed_sensitivity.py'))
    m_inj = re.search(r'注入回归 \*\*(\d+) 组\*\*', current_para)
    check('G15 放行页注入回归组数与脚本一致',
          bool(m_inj)
          and int(m_inj.group(1)) == len(set(m_groups)) + len(set(i_groups)) + len(set(s_groups)) + len(set(c_groups)) + len(set(n_groups))
          and len(set(m_groups)) == 17 and len(set(i_groups)) == 7 and len(set(s_groups)) == 12 and len(set(c_groups)) == 4
          and len(set(n_groups)) == 4,
          [m_inj and m_inj.group(1), len(set(m_groups)), len(set(i_groups)), len(set(s_groups)), len(set(c_groups)), len(set(n_groups))])
    check('G16 放行页行为断言项数与脚本自报一致',
          '可视化行为断言 **24 项**' in checklist and '桌面形态行为断言 **49 项**' in checklist
          and '24 项行为断言' in checklist)
    # 只看「现行口径」段；历史说明里回顾旧数字是允许的
    current = checklist.split('现行口径', 1)[-1].split('\n\n', 1)[0]
    check('G17 现行口径段无旧漂移数字 37 symbol / 57 按钮 / 22 套',
          not re.search(r'37 个 SVG symbol|57 个图形按钮|22 套断言|26 套断言', current), current[:160])
    check('G18 行为断言注释组数与实际一致（8 类 → 7 组）',
          '注入 7 组语义回归' in visual_py and '8 类语义回归' not in visual_py)
    check('G19 放行页挂上防回退门禁说明', 'test_build_gate_static.py' in checklist)

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        sys.exit(1)
    print('编译期门禁与口径防回退断言全部通过（%d 项）' % len(PASS))


if __name__ == '__main__':
    main()
