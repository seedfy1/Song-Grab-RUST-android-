#!/usr/bin/env python3
"""紧凑视图（页面内精简布局）整体移除的反向锁断言。

用户裁决：按钮和实际功能都删掉、不要保留。本套件的检查全部是「断言不存在」，
把任意入口注入回来都会转红（由 verify_compact_removal_sensitivity.py 自证敏感）。
不删减既有 25 套断言，只把相关条目按新代次改写为反向锁。
"""
import re
import sys
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def read(p):
    return (APP / p).read_text(encoding='utf-8')


def main():
    hh = read('src/index.html')
    pj = read('src/player.js')
    mj = read('src/main.js')
    pc = read('src/player.css')
    ic = read('src/icon-buttons.css')
    lib = read('src-tauri/src/lib.rs')
    dc = read('src-tauri/src/l5/desktop_commands.rs')
    sc = read('docs/SHORTCUTS.md')
    checklist = read('docs/交付校验.md')
    shortcuts_py = read('tests/test_shortcuts_static.py')
    window_py = read('tests/test_window_mini_static.py')
    visual_cjs = read('tests/verify_visual_behavior.cjs')
    desktop_cjs = read('tests/verify_desktop_behavior.cjs')
    repro = read('tests/repro_visual_regressions.cjs')

    # ---- X1 按钮与可访问名 ----
    check('X1 HTML 中紧凑视图按钮与文案彻底不存在',
          'id="plBtnMini"' not in hh and '紧凑视图' not in hh and '退出紧凑视图' not in hh)

    # ---- X2 前端状态 / 函数 / 快捷键 / 绑定 ----
    compact_tokens = ['function toggleCompactView()', 'toggleCompactView(', 'state.compact',
                      'compact: false', "case 'compact'", "action: 'compact'",
                      "'KeyE'", 'plBtnMini', 'is-compact']
    hit = [t for t in compact_tokens if t in pj]
    check('X2 player.js 无紧凑状态/函数/分派/快捷键/绑定/类名', not hit, hit)

    # ---- X3 CSS 规则 ----
    check('X3 两套 CSS 均无 is-compact 精简布局规则',
          'is-compact' not in pc and 'is-compact' not in ic
          and '#playerView.is-compact' not in pc + ic)

    # ---- X4 main.js 材质注释已中性化，分帧功能本身保留 ----
    check('X4 材质引擎注释不再指向紧凑视图，但分帧实现保留',
          '紧凑视图' not in mj
          and 'const MAX_NEW_TEX_PER_FRAME = 6;' in mj
          and 'if (!g.getClientRects().length) return;' in mj)

    # ---- X5 Rust 侧无页面布局命令/状态 ----
    check('X5 Rust 命令面无 compact_view，迷你窗口仍是原生窗口级',
          'compact_view' not in lib and 'compact_view' not in dc
          and 'win.set_size(LogicalSize' in dc and 'win.set_decorations(false)' in dc
          and 'mini_size_is_compact' not in dc)

    # ---- X6 快捷键表口径 ----
    seg = pj[pj.index('const PLAYER_SHORTCUTS'):pj.index('const RATE_STEPS')]
    rows = re.findall(r"\{\s*code:\s*'([^']+)'", seg)
    check('X6 应用内快捷键 30 条、E 键闲置、无 compact 动作',
          len(rows) == 30 and 'KeyE' not in rows and 'compact' not in seg)

    # ---- X7 现行文档明确登记移除 ----
    check('X7 现行文档登记「整体移除、E 键不猜着改派」',
          '整体移除' in sc and '不猜着改派' in sc
          and '整体移除' in checklist and '紧凑视图' in checklist)

    # ---- X8 断言与行为脚本自身不含旧功能正向断言 ----
    check('X8 快捷键/迷你窗口断言改为反向锁',
          '紧凑视图快捷键与入口已彻底移除' in shortcuts_py
          and 'W02 紧凑视图按钮 / 状态 / 函数 / CSS / 快捷键 / 绑定全部不存在' in window_py)
    check('X9 行为脚本不再调用 toggleCompactView（仅 typeof 反向检查）',
          all('toggleCompactView()' not in x for x in (visual_cjs, desktop_cjs))
          and 'typeof toggleCompactView' in visual_cjs
          and 'typeof toggleCompactView' in desktop_cjs)
    check('X10 复现脚本 R1 升级为「入口已整体移除」',
          'compactEntryRemoved' in repro and '入口已整体移除' in repro)

    # ---- X11 其余口径未受影响 ----
    syms = re.findall(r'<symbol[^>]*id="', hh)
    btns = re.findall(r'<button[^>]*class="[^"]*sg-ico-btn[^"]*"', hh)
    map_rows = [l for l in read('docs/icon-button-map.txt').splitlines() if l.strip()]
    check('X11 symbol / 图形按钮 / 映射表口径不变（38 / 59 / 59）',
          len(syms) == 38 and len(btns) == 59 and len(map_rows) == 59,
          [len(syms), len(btns), len(map_rows)])

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), '; '.join(FAILS)))
        return 1
    print('紧凑视图整体移除反向锁全部通过（%d 项）' % len(PASS))
    return 0


if __name__ == '__main__':
    sys.exit(main())
