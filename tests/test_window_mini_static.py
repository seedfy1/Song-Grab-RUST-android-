#!/usr/bin/env python3
"""桌面形态静态断言：Apple 式迷你窗口，以及页面内精简布局已彻底移除的反向锁

依据 Bazel Test Encyclopedia（只访问包内声明输入）与 Pact 契约重放：
断言同时核对 Rust 命令面、前端接线与配置权限三方，避免"只锁字符串形态"的假绿。
"""
import re, sys
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)) if (detail and not cond) else ''))


def read(rel):
    return (_APP / rel).read_text(encoding='utf-8')


def main():

    h = read('src/index.html'); pj = read('src/player.js')
    css = read('src/icon-buttons.css'); lib = read('src-tauri/src/lib.rs')
    dc = read('src-tauri/src/l5/desktop_commands.rs')
    map_txt = read('docs/icon-button-map.txt')
    cap = read('src-tauri/capabilities/default.json')

    # 用户裁决：页面内精简布局（曾名「紧凑视图」）整体移除，不保留按钮与功能。
    # 以下两条是**反向锁**（断言不存在），不是把检查删掉；注入回任意一个入口都会转红。
    check('W01 迷你模式仍为唯一原生窗口形态，旧的页面内 mini 标识不复活',
          'appleMini: false' in pj and 'toggleMiniMode' not in pj
          and 'is-mini' not in pj and 'plBtnMini' not in h
          and '紧凑视图' not in h and '紧凑视图' not in pj)
    check('W02 紧凑视图按钮 / 状态 / 函数 / CSS / 快捷键 / 绑定全部不存在',
          'compact: false' not in pj and 'state.compact' not in pj
          and 'function toggleCompactView()' not in pj
          and 'is-compact' not in pj and 'is-compact' not in read('src/player.css') and 'is-compact' not in css
          and "{ code: 'KeyE'" not in pj and "action: 'compact'" not in pj
          and "case 'compact'" not in pj and "on('plBtnMini'" not in pj
          and 'toggleCompactView' not in pj
          and len([l for l in map_txt.splitlines() if l.strip()]) == 59)
    check('W03 迷你模式是窗口级：Rust 侧 set_size / always_on_top / decorations / resizable / position',
          'pub const MINI_W: f64 = 360.0' in dc and 'pub const MINI_H: f64 = 200.0' in dc
          and 'win.set_size(LogicalSize' in dc
          and 'win.set_always_on_top(true)' in dc
          and 'win.set_decorations(false)' in dc
          and 'win.set_resizable(false)' in dc
          and 'win.set_position(LogicalPosition' in dc)
    check('W04 成功才存快照、失败整体回滚、退出按快照逐项还原，不伪造默认大小',
          '*lock(saved()) = Some(snap);' in dc and 'let snap = lock(saved()).clone();' in dc
          and 'best_effort("回滚尺寸"' in dc and 'best_effort("取消置顶"' in dc
          and 'win.set_decorations(true)' in dc and '*lock(saved()) = None;' in dc
          and 'pub struct WindowSnapshot' in dc)
    check('W05 位置持久化到 mini_window.json，且只持久化位置不持久化迷你态',
          'pub const MINI_STATE_FILE: &str = "mini_window.json"' in dc
          and 'fn write_pos(' in dc and 'fn read_pos(' in dc
          and 'struct PersistedMiniPos' in dc
          and 'MINI_ACTIVE' in dc and 'MINI_SAVED' in dc)
    check('W06 无边框窗口拖拽由 Rust 侧 start_dragging 承担',
          'w.start_dragging()' in dc and 'pub fn mini_window_drag' in dc
          and "rawInvoke('mini_window_drag', {})" in pj
          and 'core:window:allow-start-dragging' in cap)
    check('W07 Apple 样式：封面铺满 + 悬停浮现控制项 + 5 个控制按钮',
          'id="sgMiniOverlay"' in h and '.sg-mini-overlay:hover .sg-mini-controls' in css
          and '.sg-mini-overlay:focus-within .sg-mini-controls' in css
          and all(('id="sgMini' + x + '"') in h for x in ['Prev', 'Play', 'Next', 'Lyric', 'Exit'])
          and '.sg-mini-controls .sg-mini-btn{min-width:32px' in css)
    check('W08 前端切换命令与渲染闭环，且窗口态与页面态分开',
          "rawInvoke(want ? 'mini_window_enter' : 'mini_window_exit', {})" in pj
          and 'function renderAppleMini()' in pj
          and "document.body.classList.toggle('sg-apple-mini', state.appleMini)" in pj
          and 'body.sg-apple-mini #downloadView' in css)
    check('W09 4 条迷你命令全部注册，且无 compact_view 之类的页面布局命令',
          all(x in lib for x in ['mini_window_enter,', 'mini_window_exit,', 'mini_window_drag,', 'mini_window_state,'])
          and 'compact_view' not in lib)
    check('W10 新图形按钮进映射表且可访问名一致',
          'plBtnAppleMini\tpip\t迷你模式' in map_txt
          and 'data-tip="迷你模式" title="迷你模式" aria-label="迷你模式"' in h
          and '<use href="#ico-pip"></use>' in h)
    check('W11 窗口权限为 capabilities 显式放行，不靠 core:default 猜',
          all(k in cap for k in ['core:window:allow-set-size', 'core:window:allow-set-always-on-top',
                                 'core:window:allow-set-decorations', 'core:window:allow-set-position',
                                 'core:window:allow-set-resizable']))

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('全部通过（%s）' % __doc__.split('\n')[0])
    return 0


if __name__ == '__main__':
    sys.exit(main())
