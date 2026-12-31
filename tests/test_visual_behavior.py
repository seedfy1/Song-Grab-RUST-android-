#!/usr/bin/env python3
"""可视化/详情页/桌面歌词行为级断言：jsdom 实跑 + 注入语义回归的自敏感性验证。

对应「先精准定位并复现」：8 条复现项全部由可重放脚本坐实，修复后用真实执行
（不是源码字符串包含）验证，并注入 7 组语义回归确认断言会转红。
"""
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
VERIFY = _APP / 'tests/verify_visual_behavior.cjs'
PJS = _APP / 'src/player.js'
HTML = _APP / 'src/index.html'
CSS = _APP / 'src/icon-buttons.css'
PCSS = _APP / 'src/player.css'
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def run(src_path=None, html_path=None):
    env = dict(os.environ)
    if src_path:
        env['SG_PLAYER_JS'] = str(src_path)
    if html_path:
        env['SG_HTML'] = str(html_path)
    p = subprocess.run(['node', str(VERIFY)], env=env, capture_output=True, text=True,
                       timeout=40, cwd=str(_APP))
    m = re.search(r'RESULT:(\{.*\})', p.stdout, re.S)
    if not m:
        return {'errs': ['验证器未产出 RESULT: ' + (p.stdout + p.stderr)[:400]]}
    try:
        return json.loads(m.group(1))
    except Exception as e:
        return {'errs': ['RESULT 解析失败 ' + str(e)]}


def mutate(text, pairs, tmpdir, tag, suffix='.js'):
    out = tmpdir / ('mut_%s%s' % (tag, suffix))
    s = text
    for a, b in pairs:
        if a not in s:
            return None
        s = s.replace(a, b, 1)
    out.write_text(s, encoding='utf-8')
    return out


def main():
    src = PJS.read_text(encoding='utf-8')
    html = HTML.read_text(encoding='utf-8')
    css = CSS.read_text(encoding='utf-8')
    pcss = PCSS.read_text(encoding='utf-8')
    r = run()
    R = r.get('R', {})
    v4 = R.get('v4', {})
    check('V00 行为验证器无异常', not r.get('errs') and R.get('init') is True, r.get('errs'))

    # ---- V1 详情页开合（无紧凑布局路径）----
    check('V1 详情页打开时控制台搬入且 aria-modal=true',
          R.get('v1_opened') is True and R.get('v1_dock_in_detail') is True and R.get('v1_modal') == 'true')
    check('V2 关闭详情页后控制台归位、可见、模态撤销、body 解锁，且无紧凑入口',
          R.get('v1_closed') is False and R.get('v1_dock_home') is True
          and R.get('v1_dock_hidden') is False and R.get('v1_dock_in_detail_after') is False
          and R.get('v1_modal_after') == 'false'
          and R.get('v1_body_active') is False and R.get('v1_no_compact_entry') is True,
          [R.get('v1_closed'), R.get('v1_dock_home'), R.get('v1_modal_after')])
    check('V3 隐藏模态不再圈焦点（APG: aria-modal 不得锁进隐藏层）', R.get('v1_trap_stopped') is False)
    check('V4 紧凑视图移除后详情页可重复开合且 state 无 compact 字段',
          R.get('v1_reopen') is True and R.get('v1_no_compact_state') is True)

    # ---- V2 可视化逐行滚动与动态效果 ----
    check('V5 可视化歌词建出 12 行且高亮在第 6 行', R.get('v2_lines') == 12 and R.get('v2_on_index') == 6)
    check('V6 高亮变化不重建 DOM（transition 才有起点 → 倾斜/放大/发光真动）', R.get('v2_same_node') is True)
    check('V7 track 位移随高亮变化（歌词真正滚动）', R.get('v2_shift_moves') is True,
          [R.get('v2_shift'), R.get('v2_shift2')])
    check('V8 切歌签名变化才重建行', R.get('v2_rebuild_on_new_song') is True)
    check('V9 全程不调用 scrollIntoView（不滚动祖先链）', R.get('v3_scrollIntoView_calls') == 0)

    # ---- V4 桌面歌词首帧透明与 boot 分流 ----
    check('V10 head 内联 critical 存在且首帧即打 is-lyric-window',
          v4.get('v4_inline_present') is True and v4.get('v4_head_class') is True
          and v4.get('v4_head_inline_style') is True)
    check('V11 boot 分流不走 initPlayer（前序抛错不再让整条链失效）',
          v4.get('v4_initplayer_calls') == 0 and v4.get('v4_boot_cut') is True)
    check('V12 歌词窗口形态完整：body class / 根显示 / 有歌词行 / push 监听',
          v4.get('v4_body_class') is True and v4.get('v4_root_shown') is True
          and v4.get('v4_lines') >= 1 and 'sg-lyric-push' in v4.get('v4_listeners', []))
    check('V13 document 级拖拽委托真实发出 desktop_lyric_drag 且无异常诊断',
          v4.get('v4_drag_calls') == 1 and v4.get('v4_diag_hidden') is True)

    # ---- 静态：reduce 统一与描边兜底 ----
    check('V14 reduce 不再用 animation:none!important 停转（WCAG 2.2.2 G4 可暂停即满足）',
          '.pl-detail-bg,.pl-detail-cover,.pl-detail *{animation:none!important' not in css
          and '.sg-viz-disc,#playerView.is-playing .sg-viz-disc{animation:none!important' not in css
          and 'animation-duration:36s' in css
          and 'animation:pl-vinyl-spin 24s linear infinite!important' not in pcss)
    check('V15 歌词白字有描边兜底（浅底/深底都可读）',
          '-webkit-text-stroke' in css and 'paint-order:stroke fill' in css)
    check('V16 reduce 段落注明 G4 与 animation-play-state 依据',
          'WCAG 2.2.2' in css and 'animation-play-state' in css)

    # ---- 注入回归：断言必须对语义改动转红 ----
    with tempfile.TemporaryDirectory() as td:
        tmp = Path(td)
        cases = [
            ('I1_关闭详情页时不归位控制台',
             [('  restoreDock();', '')],
             lambda x: x['R'].get('v1_dock_hidden') is True
                       or x['R'].get('v1_dock_in_detail_after') is not False
                       or x['R'].get('v1_modal_after') != 'false'),
            ('I2_关闭详情页不撤销aria-modal',
             [("  page.setAttribute('aria-modal', 'false');", '')],
             lambda x: x['R'].get('v1_modal_after') != 'false'),
            ('I3_高亮每次重建DOM',
             [("  if (sig !== vizLyricSig) {\n    vizLyricSig = sig;", "  if (true) {\n    vizLyricSig = sig;")],
             lambda x: x['R'].get('v2_same_node') is not True),
            ('I4_删track位移',
             [("  box.style.setProperty('--viz-shift', shift.toFixed(1) + 'px');", '')],
             lambda x: x['R'].get('v2_shift_moves') is not True),
            # 前序抛错 + 删 boot 分流：复现「initPlayer 中段挂掉 → 白框/无歌词/不能拖」
            ('I5_前序抛错且退回initPlayer',
             [("  if (isDesktopLyricWindow()) { initDesktopLyricWindow(); return; }\n  initPlayer();", '  initPlayer();'),
              ('  buildSourceChips();', '  buildSourceChips(); throw new Error("injected prelude failure");')],
             lambda x: x['R'].get('v4', {}).get('v4_root_shown') is not True
                       or x['R'].get('v4', {}).get('v4_diag_hidden') is False),
            ('I7_拖拽绑到兄弟节点而非document委托',
             [("  document.addEventListener('pointerdown', e => {\n    if (e.button !== 0) return;",
               "  byId('sgLyricClose').addEventListener('pointerdown', e => {\n    if (e.button !== 0) return;")],
             lambda x: x['R'].get('v4', {}).get('v4_drag_calls', 0) != 1),
        ]
        for tag, pairs, turned_red in cases:
            mp = mutate(src, pairs, tmp, tag)
            if mp is None:
                check('注入回归 %s 被行为断言捕获' % tag, False, '变异点未命中（断言可能已过期）')
                continue
            mr = run(src_path=mp)
            check('注入回归 %s 被行为断言捕获' % tag, turned_red(mr),
                  mr.get('R', {}).get('v4') or mr.get('errs'))
        # I6 删 head 内联 script（HTML 变异走独立参数）
        mh = mutate(html, [("  <script>\n    (function(){\n      var lyric = window.__SG_DESKTOP_LYRIC__ === true || window.location.hash === '#desktop-lyric';\n      if (lyric) document.documentElement.classList.add('is-lyric-window');\n    })();\n  </script>\n", '')], tmp, 'I6_删首帧内联', '.html')
        if mh:
            # 让验证器读变异 HTML
            env = dict(os.environ); env['SG_HTML'] = str(mh)
            p = subprocess.run(['node', str(VERIFY)], env=env, capture_output=True, text=True,
                               timeout=40, cwd=str(_APP))
            mm = re.search(r'RESULT:(\{.*\})', p.stdout, re.S)
            mr6 = json.loads(mm.group(1)) if mm else {'errs': ['no RESULT']}
            check('注入回归 I6_删首帧内联 被行为断言捕获',
                  mr6.get('R', {}).get('v4', {}).get('v4_head_class') is not True)
        else:
            check('注入回归 I6_删首帧内联 被行为断言捕获', False, '变异点未命中')

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        sys.exit(1)
    print('可视化/详情页/歌词窗口行为断言全部通过（%d 项，含 7 组注入回归）' % len(PASS))


if __name__ == '__main__':
    main()
