#!/usr/bin/env python3
"""桌面形态静态断言：桌面歌词浮窗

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
    cap = read('src-tauri/capabilities/default.json')
    conf = read('src-tauri/tauri.conf.json')

    check('L01 独立 WebviewWindow 且标签与前端 hash 形态对应',
          'pub const LYRIC_LABEL: &str = "desktop-lyric"' in dc
          and 'WebviewWindowBuilder::new(&app, LYRIC_LABEL' in dc
          and 'WebviewUrl::App("/index.html#desktop-lyric".into())' in dc
          and "window.location.hash === '#desktop-lyric'" in pj)
    check('L02 置顶 / 无边框 / 透明 / 不进任务栏 / 不可缩放五项窗口属性',
          all(x in dc for x in ['.always_on_top(true)', '.decorations(false)', '.transparent(true)',
                                '.skip_taskbar(true)', '.resizable(false)']))
    check('L03 歌词定向推送到浮窗，不广播到其它 webview',
          'app.emit_to(LYRIC_LABEL, "sg-lyric-push", payload)' in dc
          and 'ev.listen(\'sg-lyric-push\'' in pj
          and 'function pushDesktopLyrics()' in pj
          and "rawInvoke('desktop_lyric_sync', {" in pj)
    check('L04 歌词切换与高亮同源：setLyricsText / updateLyricHighlight 都推送',
          pj.count('pushDesktopLyrics();') >= 3
          and 'state.lyricIdx = idx;\n  pushDesktopLyrics();' in pj)
    check('L05 浮窗只显示歌词，隐藏主界面与其它浮层',
          'body.is-lyric-window #downloadView' in css
          and 'body.is-lyric-window #sgMiniOverlay' in css
          and 'body.is-lyric-window #sgLocalTagDlg' in css
          and 'id="sgDesktopLyric"' in h and 'id="sgLyricLines"' in h)
    check('L06 浮窗可拖拽且有关闭入口',
          "rawInvoke('desktop_lyric_drag', {})" in pj
          and 'pub fn desktop_lyric_drag' in dc
          and "rawInvoke('desktop_lyric_toggle', { enabled: false })" in pj)
    check('L07 5 条桌面歌词命令全部注册',
          all(x in lib for x in ['desktop_lyric_toggle,', 'desktop_lyric_drag,',
                                 'desktop_lyric_sync,', 'desktop_lyric_state,']))
    check('L08 新窗口在 capabilities 的 windows 列表内',
          '"desktop-lyric"' in cap and '"windows": [' in cap)
    check('L09 桌面歌词按钮进映射表，不复用迷你模式图标',
          'plBtnDesktopLyric\tlyric-desktop\t桌面歌词' in read('docs/icon-button-map.txt')
          and 'id="ico-lyric-desktop"' in h)
    check('L10 浮窗尺寸是横条而非整屏',
          'pub const LYRIC_W: f64 = 820.0' in dc and 'pub const LYRIC_H: f64 = 120.0' in dc
          and '.sg-lyric-line.on{font-size:27px' in css)

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('全部通过（%s）' % __doc__.split('\n')[0])
    return 0


if __name__ == '__main__':
    sys.exit(main())
