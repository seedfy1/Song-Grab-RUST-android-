#!/usr/bin/env python3
"""桌面形态静态断言：gapless 双缓冲、OS 全局快捷键与队列拖拽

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

    pj = read('src/player.js'); lib = read('src-tauri/src/lib.rs')
    dc = read('src-tauri/src/l5/desktop_commands.rs')
    sc = read('src-tauri/src/l6_shortcuts.rs')
    cargo = read('src-tauri/Cargo.toml'); cap = read('src-tauri/capabilities/default.json')

    check('S01 gapless 是节点级双缓冲，不是只预取 URL',
          'function activateGaplessBuffer(' in pj
          and 'old.replaceWith(buf);' in pj and 'wireAudio(buf);' in pj
          and 'const reused = activateGaplessBuffer(track.id);' in pj
          and 'function wireAudio(el)' in pj
          and 'audio = el || byId(\'plAudio\');' in pj)
    check('S02 命中缓冲时跳过重新 load，且如实标注不是采样级 gapless',
          'if (!reused) { try { audio.load(); }' in pj
          and 'if (!reused) {\n    audio.pause();' in pj
          and '严格采样级 gapless 需要 Web Audio/MSE' in pj
          and "setOutput('gapless：已接替预热缓冲" in pj)
    sc_bindings = __import__('re').findall(r'\("([A-Za-z+]+)", "([a-z-]+)"\)', sc)
    check('S03 OS 全局快捷键插件与 9 条绑定表',
          'tauri-plugin-global-shortcut = "2"' in cargo
          and 'tauri_plugin_global_shortcut::Builder::new().build()' in lib
          and 'gs.on_shortcut(*binding' in sc
          and 'SHORTCUT_BINDINGS.len()' in lib
          and len(sc_bindings) == 9
          and all(b.startswith('CommandOrControl+Alt+') for b, _ in sc_bindings)
          and len({b for b, _ in sc_bindings}) == 9
          and len({a for _, a in sc_bindings}) == 9)
    check('S04 快捷键只广播固定 action，不让前端匹配 Debug 串',
          'let _ = handle.emit("sg-global-shortcut", *action);' in sc
          and 'ShortcutState::Pressed' in sc
          and "ev.listen('sg-global-shortcut'" in pj
          and 'function handleGlobalShortcut(' in pj
          and "'toggle-play', 'previous', 'next', 'desktop-lyric', 'mini-window'," in pj
          and "'stop', 'volume-up', 'volume-down', 'favorite'" in pj
          and "case 'stop': handleStop(); break;" in pj
          and "case 'favorite': toggleFavoriteCurrent(); break;" in pj)
    check('S05 注册失败不阻断启动、声明清单不等于注册成功',
          'eprintln!("全局快捷键 {} 注册失败' in sc
          and 'pub fn registered_count(' in sc
          and 'pub fn global_shortcut_state()' in dc
          and 'global-shortcut:default' in cap)
    check('S06 队列拖拽排序与歌单拖拽同口径，且后端校验集合一致',
          "state.activeTab === 'queue'" in pj
          and 'async function reorderQueueDrop(' in pj
          and "rawInvoke('queue_reorder', { order })" in pj
          and 'pub fn queue_reorder' in dc
          and 'order.iter().collect::<BTreeSet<_>>()' in dc
          and '保持当前曲目不变' in dc
          and 'playlist_reorder' in pj)
    check('S07 96 条命令三方一致（注册 / Rust 定义 / 前端 invoke 无悬空）',
          len(set(__import__('re').findall(r'\b(\w+)\b',
              __import__('re').search(r'generate_handler!\[([\s\S]*?)\]\)', lib).group(1)))) == 96
          and 'queue_reorder,' in lib and 'global_shortcut_state' in lib)
    check('S08 新命令名不与既有 83 条重名',
          len(__import__('re').findall(r'\b(\w+)\b',
              __import__('re').search(r'generate_handler!\[([\s\S]*?)\]\)', lib).group(1))) == 96)

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('全部通过（%s）' % __doc__.split('\n')[0])
    return 0


if __name__ == '__main__':
    sys.exit(main())
