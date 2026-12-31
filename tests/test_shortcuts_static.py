#!/usr/bin/env python3
"""快捷键静态断言：三方契约重放（Rust 绑定 ↔ Rust actions ↔ 前端 GLOBAL_ACTIONS ↔ 分派分支）
+ 应用内表结构 + 可发现性 + 权威依据 + 范围边界。

社区依据：Apple HIG「标准键盘快捷键」不重定义、YouTube K/Space、VLC S/P/M/L、
MPV/VLC [ ]、Web 惯例 `/` 聚焦搜索、WAI-ARIA `aria-keyshortcuts`、Bazel 契约重放。
"""
import json
import re
import sys
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
PJ = _APP / 'src/player.js'
MJ = _APP / 'src/main.js'
CSS = _APP / 'src/icon-buttons.css'
HTML = _APP / 'src/index.html'
SC = _APP / 'src-tauri/src/l6_shortcuts.rs'
DOC = _APP / 'docs/SHORTCUTS.md'
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def read(p):
    return p.read_text(encoding='utf-8')


def main():
    pj, mj, css, html, sc, doc = (read(x) for x in (PJ, MJ, CSS, HTML, SC, DOC))

    # ---- 1. 应用内表结构（单一事实源） ----
    rows = re.findall(r"\{\s*code:\s*'([^']+)',\s*key:\s*'([^']*)',\s*action:\s*'([^']+)',\s*btn:\s*'([^']*)',\s*desc:\s*'([^']*)'\s*\}", pj)
    check('A01 PLAYER_SHORTCUTS 单一事实源含 30 条完整记录', len(rows) == 30, len(rows))
    codes = [r[0] for r in rows]
    check('A02 code 无重复', len(codes) == len(set(codes)))
    check('A03 表内 code 均为 KeyboardEvent.code 合法形态',
          all(re.fullmatch(r"(Key[A-Z]|Digit[1-6]|Arrow(Left|Right|Up|Down)|Bracket(Left|Right)|Space|Slash)", c) for c in codes),
          [c for c in codes if not re.fullmatch(r"(Key[A-Z]|Digit[1-6]|Arrow(Left|Right|Up|Down)|Bracket(Left|Right)|Space|Slash)", c)])
    check('A04 历史裁决不复活 N/B，且 D/A 仍在',
          'KeyN' not in codes and 'KeyB' not in codes and 'KeyD' in codes and 'KeyA' in codes)
    btns = {r[3] for r in rows if r[3]}
    missing = [b for b in sorted(btns) if 'id="%s"' % b not in html]
    check('A05 提示表引用的按钮 id 全部存在', not missing, missing)
    # 收紧口径：紧凑视图的按钮、状态、函数、快捷键、CSS 规则全部不得回潮
    check('A06 紧凑视图快捷键与入口已彻底移除（E 闲置，不猜着改派）',
          'KeyE' not in codes and 'compact' not in {r[2] for r in rows}
          and "case 'compact'" not in pj and 'plBtnMini' not in html
          and 'toggleCompactView' not in pj and 'is-compact' not in css)

    # ---- 2. 分发覆盖：每个 action 都有分支 ----
    actions = {r[2] for r in rows}
    dbody = pj[pj.index('function dispatchShortcut(action) {'):pj.index('/** 可发现性')]
    cases = set(re.findall(r"case '([a-z-]+)':", dbody))
    lib_actions = actions - {a for a in actions if a.startswith('lib-tab-')}
    check('A07 表内每个 action 都有 dispatch 分支（lib-tab-* 走统一前缀分支）',
          lib_actions <= cases and "action.startsWith('lib-tab-')" in pj,
          sorted(lib_actions - cases))
    check('A08 dispatch 分支不残留无表项孤儿',
          not (cases - lib_actions - {'toggle-play', 'previous', 'next', 'desktop-lyric', 'mini-window',
                                      'stop', 'volume-up', 'volume-down', 'favorite'}),
          sorted(cases - lib_actions))

    # ---- 3. 安全与保留键（Apple HIG） ----
    check('A09 输入框焦点与 ctrl/meta/alt/shift 组合一律不放行',
          "if (e.key === 'Escape' || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;" in pj
          and "['INPUT', 'TEXTAREA', 'SELECT'].includes(tag)" in pj
          and "installPlayerShortcuts();" in pj)
    check('A10 不重定义 Command-F / Command-L / Ctrl+F 等系统保留组合',
          not re.search(r"(ctrlKey|metaKey)\s*&&\s*e\.code\s*===\s*'Key[FL]'", pj)
          and 'Command-F' in doc and 'Apple HIG' in doc)

    # ---- 4. 可发现性：aria-keyshortcuts / 键帽 / tooltip 主体不变 ----
    check('A11 aria-keyshortcuts 由表聚合写入按钮',
          "el.setAttribute('aria-keyshortcuts', keys.join(' '))" in pj
          and "el.dataset.shortcut = keys.join(' / ')" in pj
          and 'function applyShortcutHints()' in pj)
    check('A12 tooltip 键帽是独立 aria-hidden 元素，主体提示文字不改',
          'sg-ico-tip-key' in mj and "'aria-hidden', 'true'" in mj
          and "tip.textContent = text;" in mj and "const sc = btn.dataset.shortcut;" in mj
          and 'data-tip="一键播放"' in html)
    check('A13 键帽样式与高对比降级齐备',
          '.sg-ico-tip-key' in css and '@media (forced-colors: active)' in css
          and '.sg-ico-tip-key{border-color:CanvasText' in css)

    # ---- 5. 三方契约重放（Rust 绑定 ↔ Rust actions ↔ 前端 GLOBAL_ACTIONS） ----
    bindings = re.findall(r'\("([A-Za-z+]+)", "([a-z-]+)"\)', sc)
    rust_actions = re.search(r'pub const SHORTCUT_ACTIONS: &\[&str\] = &\[([\s\S]*?)\];', sc).group(1)
    rust_set = set(re.findall(r'"([a-z-]+)"', rust_actions))
    js_act = re.search(r'const GLOBAL_ACTIONS = Object\.freeze\(\[([\s\S]*?)\]\);', pj).group(1)
    js_set = set(re.findall(r"'([a-z-]+)'", js_act))
    bind_set = {a for _, a in bindings}
    check('B01 9 条绑定 / 9 个 Rust action / 9 个前端 action 三方集合一致',
          len(bindings) == 9 and bind_set == rust_set == js_set and len(js_set) == 9,
          {'bindings': len(bindings), 'rust': rust_set, 'js': js_set})
    check('B02 绑定统一 CommandOrControl+Alt 前缀且无重复',
          all(b.startswith('CommandOrControl+Alt+') for b, _ in bindings)
          and len({b for b, _ in bindings}) == 9)
    check('B03 每个全局 action 在 handleGlobalShortcut 都有 case',
          all(("case '%s':" % a) in pj for a in js_set),
          [a for a in js_set if "case '%s':" % a not in pj])
    check('B04 新增 4 条全局动作（停止 / 音量 / 收藏）有实现',
          "case 'stop': handleStop(); break;" in pj
          and "case 'favorite': toggleFavoriteCurrent(); break;" in pj
          and "case 'volume-up': case 'volume-down':" in pj
          and 'onVolumeInput(); break;' in pj)

    # ---- 6. 权威依据与范围文档 ----
    check('C01 文档登记权威依据与历史裁决',
          all(x in doc for x in ('Apple HIG', 'YouTube', 'VLC', 'mpv', 'aria-keyshortcuts', 'D / A', '替换 N / B')))
    check('C02 文档明确「刻意不配键」的范围与理由',
          '破坏性' in doc and '弹窗' in doc and '调试' in doc)
    check('C03 代码注释与文档口径一致（不重定义标准键、无修饰单键）',
          'Apple HIG' in pj and 'WAI-ARIA' in pj and 'VLC' in pj)

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('快捷键静态断言全部通过（%d 项）' % len(PASS))
    return 0


if __name__ == '__main__':
    sys.exit(main())
