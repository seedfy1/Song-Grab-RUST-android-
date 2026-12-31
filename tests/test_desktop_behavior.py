#!/usr/bin/env python3
"""桌面形态行为级断言：jsdom 实跑事件链 + 注入语义 bug 的自敏感性回归。

针对两轮审查的 #2「断言假绿盲区」：本套件不靠"源码里有没有某段字符串"判完成，
而是真实执行 src/player.js 的拖拽/状态同步/CORS/启动恢复链路，并注入 6 类语义回归
确认断言会转红（Bazel Test Encyclopedia 的 hermetic 输入 + 变异测试口径）。
"""
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
VERIFY = _APP / 'tests/verify_desktop_behavior.cjs'
PJS = _APP / 'src/player.js'
DC = _APP / 'src-tauri/src/l5/desktop_commands.rs'
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def run(src_path=None):
    env = dict(os.environ)
    if src_path:
        env['SG_PLAYER_JS'] = str(src_path)
    p = subprocess.run(['node', str(VERIFY)], env=env, capture_output=True, text=True,
                       timeout=40, cwd=str(_APP))
    m = re.search(r'RESULT:(\{.*\})', p.stdout, re.S)
    if not m:
        return {'errs': ['验证器未产出 RESULT: ' + (p.stdout + p.stderr)[:300]]}
    try:
        return json.loads(m.group(1))
    except Exception as e:
        return {'errs': ['RESULT 解析失败 ' + str(e)]}


def mutate(text, pairs, tmpdir, tag):
    """把变异源码写到包内临时目录，返回路径。"""
    out = tmpdir / ('mut_%s.js' % tag)
    s = text
    for a, b in pairs:
        if a not in s:
            return None
        s = s.replace(a, b, 1)
    out.write_text(s, encoding='utf-8')
    return out


def main():
    r = run()
    check('D00 行为验证器无异常', not r.get('errs') and r.get('init') is True, r.get('errs'))

    # ---- B1 拖拽页判据单一事实源，渲染层与守卫共用 ----
    check('B1 isDragSortTab 四态正确（queue/歌单详情可拖，results/歌单根目录不可拖）',
          r.get('b1_queue') is True and r.get('b1_results') is False
          and r.get('b1_playlists_root') is False and r.get('b1_playlists_detail') is True)

    # ---- B2/B3 队列拖拽真实可达且后端收到正确 order ----
    check('B2 queue 页 dragstart 真的设置 dragIdx（守卫未拦死新分支）',
          r.get('b2_dragIdx') == 0, r.get('b2_dragIdx'))
    check('B3 drop 发出恰好 1 条 queue_reorder 且 order 为 0→2 的重排结果',
          r.get('b3_calls') == 1 and r.get('b3_order') == ['b', 'c', 'a']
          and r.get('b3_queue') == ['b', 'c', 'a'], [r.get('b3_calls'), r.get('b3_order'), r.get('b3_queue')])

    # ---- B4 末尾越界被拒 ----
    check('B4 to=-1 不产生 reorder 且队列不变（R2-D 误报的反证也落进行为门禁）',
          r.get('b4_reorder') == 0 and r.get('b4_unchanged') is True)

    # ---- B5 窗口态回写：Rust emit_to 的监听真实生效 ----
    check('B5 sg-desktop-lyric-state 同步 state 与 aria-pressed（开/关双向）',
          r.get('b5_on') == {'state': True, 'aria': 'true'}
          and r.get('b5_off') == {'state': False, 'aria': 'false'}
          and 'sg-desktop-lyric-state' in r.get('listeners', []), [r.get('b5_on'), r.get('b5_off')])

    # ---- B6 gapless 预热节点 CORS 在 src 之前 ----
    check('B6 预热 audio 在带 src 时 crossOrigin=anonymous（CORS 时序修复生效）',
          r.get('b6_prefetchCross') == 'anonymous' and r.get('b6_hasSrc') is True)

    # ---- B7 启动双向同步与本地目录恢复 ----
    check('B7 启动读取两个窗口态命令并重新放行+扫描持久化目录',
          set(r.get('b7_startup', [])) >= {'mini_window_state', 'desktop_lyric_state', 'local_allow_dir', 'local_scan'},
          r.get('b7_startup'))

    # ---- D 组：详情页歌词滚动 / 退出复位 / 搜索可达（用户三连问题） ----
    check('D1 歌词自动滚动不调用 scrollIntoView（不牵动祖先链）',
          r.get('d1_siv') == 0, r.get('d1_siv'))
    check('D2 底层侧栏与 body 的 scrollTop 不被歌词高亮带动（控制台不动）',
          r.get('d2_side') == 137 and r.get('d2_body') == 88,
          [r.get('d2_side'), r.get('d2_body')])
    check('D3 只滚动详情页歌词容器且高亮行唯一',
          (r.get('d3_box') or 0) > 0 and r.get('d3_on') == 1, [r.get('d3_box'), r.get('d3_on')])
    check('D4 退出后主视图/侧栏/歌词容器全部复位到最上方且模态 class 清除',
          r.get('d4_side') == 0 and r.get('d4_body') == 0 and r.get('d4_box') == 0
          and r.get('d4_class') is False)
    check('D5 退出后搜索框可聚焦、未被 inert/disabled/hidden 阻断',
          r.get('d5_search') == {'inert': False, 'disabled': False, 'connected': True,
                                 'hidden': False, 'focusable': True}, r.get('d5_search'))

    # ---- Rust 侧结构化（与行为链互为补充） ----
    dc = DC.read_text(encoding='utf-8')
    check('B8 歌词开关状态定向回写主窗口，且不再抢焦点',
          'emit_to("main", "sg-desktop-lyric-state", open)' in dc
          and 'set_focus()' not in dc)
    check('B9 mini_window_state 读真实窗口尺寸/位置而非常量',
          'w.inner_size().ok()' in dc and 'w.outer_position().ok()' in dc
          and 'pub fn mini_window_state(app: AppHandle)' in dc)
    check('B10 重复进入不覆盖快照、失败整体回滚、写失败留痕、标签 trim 比较',
          'let already = *lock(flag());' in dc and 'if already {' in dc
          and '迷你窗口位置保存失败' in dc
          and 'best_effort("回滚尺寸"' in dc and '已回滚' in dc
          and 'let snap = lock(saved()).clone();' in dc
          and 'after.title.trim()' in (_APP / 'src-tauri/src/l1/local_library.rs').read_text(encoding='utf-8'))

    # ---- E 组：快捷键真实派发 ----
    check('E1 KeyS 停止播放并阻止默认行为',
          r.get('e1_stop') == 1 and r.get('e1_prevented') is True, [r.get('e1_stop'), r.get('e1_prevented')])
    check('E2 KeyH / KeyR / BracketRight 各自触发对应命令',
          r.get('e2_shuffle') == 1 and r.get('e3_repeat') == 1 and r.get('e4_rate') == 1,
          [r.get('e2_shuffle'), r.get('e3_repeat'), r.get('e4_rate')])
    check('E3 Digit3 切到我的收藏、Slash 聚焦搜索框',
          r.get('e5_tab') == 'favorites' and r.get('e6_focus') is True)
    check('E4 KeyC 折叠控制台并同步 aria-expanded',
          r.get('e7_dock') == {'collapsed': True, 'aria': 'false'}, r.get('e7_dock'))
    check('E5 输入框焦点 / Ctrl / Shift 组合均不触发快捷键',
          r.get('e8_input') == 0 and r.get('e8_ctrl') == 0 and r.get('e8_shift') == 0,
          [r.get('e8_input'), r.get('e8_ctrl'), r.get('e8_shift')])
    check('E6 aria-keyshortcuts 聚合与 tooltip 键帽数据正确',
          r.get('e9_hints') == {'stop': 'S', 'stopTip': 'S', 'play': 'Space K', 'query': '/'},
          r.get('e9_hints'))
    check('E7 新增全局 action favorite 分派不抛异常',
          r.get('e10_globalFavorite') is True and not r.get('errs'))

    # ---- F 组：本轮截图问题 ----
    check('F1 7 个音源 chip 选中态 class / aria-pressed 同步翻转',
          r.get('f1_total') == 7 and r.get('f1_initial') == {'on': True, 'aria': 'true'}
          and r.get('f1_off') == {'on': False, 'aria': 'false'}
          and r.get('f1_on') == {'on': True, 'aria': 'true'},
          [r.get('f1_total'), r.get('f1_initial'), r.get('f1_off'), r.get('f1_on')])
    check('F2 「正在播放」侧栏码率与条目/解析结果同口径',
          r.get('f2_track') == '码率：1114 kbps' and r.get('f2_resolved') == '码率：320 kbps'
          and r.get('f2_reset') == '码率：1114 kbps',
          [r.get('f2_track'), r.get('f2_resolved'), r.get('f2_reset')])
    check('F3 页面内精简布局已整体移除且详情页开合不抛异常',
          r.get('f3_no_compact') is True and r.get('f3_detail_reopen') is True and not r.get('errs'))
    check('F4 迷你命令失败时给出可见错误且状态/浮层不变',
          r.get('f4_state') is False and r.get('f4_overlay') is True
          and '迷你窗口切换失败' in (r.get('f4_output') or '')
          and '迷你窗口切换失败' in (r.get('f4_status') or ''),
          [r.get('f4_state'), r.get('f4_overlay'), r.get('f4_output'), r.get('f4_status')])

    # ---- G 组：详情页控制台 / combobox / 可视化 / 歌词窗口 ----
    check('G1 详情页展开控制台后倍速/循环真实派发命令（按钮不再「没反应」）',
          sorted(r.get('g1_commands', [])) == ['player_set_rate', 'player_set_repeat']
          and r.get('g1_dockParent') == 'plDetailDockHost', [r.get('g1_commands'), r.get('g1_dockParent')])
    check('G2 APG combobox 展开/选中/回写/关闭态一致',
          r.get('g2_open') == {'expanded': 'true', 'hidden': False}
          and r.get('g2_value') == 'jazz' and r.get('g2_label') == '爵士'
          and r.get('g2_closed') == 'false' and r.get('g2_selected') == 'jazz',
          [r.get('g2_open'), r.get('g2_value'), r.get('g2_label'), r.get('g2_closed')])
    check('G3 可视化常态↔图6 切换、歌词同源高亮、相位同步、退出',
          r.get('g3_open') == {'hidden': False, 'pressed': 'true', 'body': True}
          and r.get('g3_lines') == 2 and r.get('g3_on') == '第二行'
          and r.get('g3_playing') is True and r.get('g3_paused') is True
          and r.get('g3_close') is True,
          [r.get('g3_open'), r.get('g3_lines'), r.get('g3_on'), r.get('g3_close')])
    check('G4 桌面歌词按行推送且高亮行号正确',
          r.get('g4_sync') == [{'text': 'A 行\nB 行', 'index': 1}], r.get('g4_sync'))
    check('G5 注入窗口标记优先识别歌词窗口，未注入时回落 hash 判据',
          r.get('g5_ident') is True and r.get('g5_hashOnly') is False and not r.get('errs'),
          [r.get('g5_ident'), r.get('g5_hashOnly'), r.get('errs')])

    # ---- 注入实验：证明本套件对语义回归敏感（不是只锁字符串形态） ----
    src = PJS.read_text(encoding='utf-8')
    with tempfile.TemporaryDirectory(dir=str(_APP), prefix='.mut_tmp_') as td:
        tmp = Path(td)
        cases = [
            ('M1_守卫退回旧版',
             [("if (!isDragSortTab()) return;", "if (state.activeTab !== 'playlists' || !state.activePlaylistId) return;")],
             lambda x: x.get('b2_dragIdx') is None or x.get('b3_calls') == 0),
            ('M2_判据漏掉queue分支',
             [("return (state.activeTab === 'playlists' && Boolean(state.activePlaylistId)) || state.activeTab === 'queue';",
               "return state.activeTab === 'playlists' && Boolean(state.activePlaylistId);")],
             lambda x: x.get('b1_queue') is not True or x.get('b3_calls') == 0),
            ('M3_删窗口态监听',
             [("ev.listen('sg-desktop-lyric-state', e => applyDesktopLyricState(e && e.payload));", "")],
             lambda x: x.get('b5_on') is None),
            ('M4_删预热CORS设置',
             [("if (state.streamBase && state.streamToken) state.prefetchAudioEl.crossOrigin = 'anonymous';", "")],
             lambda x: x.get('b6_prefetchCross') != 'anonymous'),
            ('M5_放宽reorder越界校验',
             [("if (to < 0 || to >= tracks.length || from === to) return;", "if (from === to) return;")],
             lambda x: x.get('b4_reorder') != 0 or x.get('b4_unchanged') is not True),
            ('M6_删启动目录恢复',
             [("rawInvoke('local_allow_dir', { dir: d }).then(async allow => {", "Promise.resolve({ ok: false }).then(async allow => {")],
             lambda x: 'local_scan' not in x.get('b7_startup', [])),
            ('M7_歌词滚动退回scrollIntoView',
             [("box.scrollTop += (r.top + r.height / 2) - (b.top + b.height / 2);",
               "active.scrollIntoView({ block: 'center' });")],
             lambda x: x.get('d1_siv') != 0),
            ('M8_退出不复位主视图',
             [("  resetMainScrollTop();", "")],
             lambda x: x.get('d4_side') != 0 or x.get('d4_body') != 0),
            ('M9_删快捷键安装调用',
             [("  installPlayerShortcuts();", "")],
             lambda x: x.get('e1_stop') == 0 or x.get('e9_hints', {}).get('stop') is None),
            ('M10_删shift组合守卫',
             [(" || e.altKey || e.shiftKey", " || e.altKey")],
             lambda x: x.get('e8_shift') != 0),
            ('M11_KeyS改绑next',
             [("{ code: 'KeyS',        key: 'S',     action: 'stop',",
               "{ code: 'KeyS',        key: 'S',     action: 'next',")],
             lambda x: x.get('e1_stop') == 0),
            ('M12_删侧栏码率同步',
             [("  updateNowBitrate();\n  if (state.detailOpen) updateDetailMeta();", "  if (state.detailOpen) updateDetailMeta();")],
             lambda x: x.get('f2_track') != '码率：1114 kbps'),
            ('M13_码率忽略解析结果',
             [("const b = (resolved && Number(resolved.bitrate) > 0) ? Number(resolved.bitrate)\n    : (t && Number(t.bitrate) > 0 ? Number(t.bitrate) : 0);",
               "const b = t && Number(t.bitrate) > 0 ? Number(t.bitrate) : 0;")],
             lambda x: x.get('f2_resolved') != '码率：320 kbps'),
            ('M14_迷你失败不提示',
             [("    setOutput(msg, 'error');", "")],
             lambda x: '迷你窗口切换失败' not in (x.get('f4_output') or '')),
            ('M15_删控制台事件委托',
             [("e.target.closest('.pl-rate')", "null && e.target.closest('.pl-rate')")],
             lambda x: 'player_set_rate' not in (x.get('g1_commands') or [])),
            ('M16_歌词推回无换行串',
             [("lines.length ? lines.join('\\n')", "lines.join('')")],
             lambda x: 'A 行\nB 行' not in str(x.get('g4_sync'))),
            ('M17_可视化不切层',
             [("  page.hidden = !want;", "  // page.hidden = !want;")],
             lambda x: (x.get('g3_open') or {}).get('hidden') is not False),
        ]
        for tag, pairs, should_turn_red in cases:
            p = mutate(src, pairs, tmp, tag)
            if p is None:
                check('注入实验 ' + tag + ' 可构造', False, '变异锚点未命中')
                continue
            mr = run(p)
            check('注入回归 ' + tag + ' 被行为断言捕获', should_turn_red(mr),
                  {'b1': mr.get('b1_queue'), 'b2': mr.get('b2_dragIdx'), 'b3': mr.get('b3_calls'),
                   'b4': mr.get('b4_reorder'), 'b5': mr.get('b5_on'), 'b6': mr.get('b6_prefetchCross'),
                   'b7': mr.get('b7_startup'), 'errs': mr.get('errs')})

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('桌面形态行为断言全部通过（%d 项，含 17 组注入回归）' % len(PASS))
    return 0


if __name__ == '__main__':
    sys.exit(main())
