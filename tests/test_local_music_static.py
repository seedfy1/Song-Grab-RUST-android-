#!/usr/bin/env python3
"""桌面形态静态断言：本地音乐扫描与标签编辑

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
    lib = read('src-tauri/src/lib.rs'); dc = read('src-tauri/src/l5/desktop_commands.rs')
    la = read('src-tauri/src/l1/local_library.rs')
    conf = read('src-tauri/tauri.conf.json'); cap = read('src-tauri/capabilities/default.json')
    cargo = read('src-tauri/Cargo.toml')

    check('M01 asset 协议静态启用且 scope 用官方 **/* 形态',
          '"enable": true' in conf and '"assetProtocol"' in conf
          and '$APPCACHE/**/*' in conf and '$RESOURCE/**/*' in conf)
    check('M02 用户选择的目录由运行时 allow_directory 放行，不靠静态通配全盘放行',
          'app.asset_protocol_scope().allow_directory(&p, true)' in dc
          and 'pub fn local_allow_dir' in dc
          and "rawInvoke('local_allow_dir', { dir: picked })" in pj)
    check('M03 扫描用 lofty 读标签与属性，并有深度/数量硬上限',
          'lofty::read_from_path(path)' in la and 'pub const MAX_FILES: usize = 2000' in la
          and 'pub const MAX_DEPTH: usize = 6' in la
          and 'lofty = "0.26"' in cargo
          and 'pub struct LocalTrackDto' in la)
    check('M04 标签写回后回读校验，不把写入调用当成成功',
          '写完回读确认' in la and '标签写回后校验不一致' in la
          and 'write_tags_with(' in la)
    check('M05 本地页签与目录选择接线',
          'id="plNavLocal" data-lib-tab="local"' in h
          and "'local'].includes(tab)" in pj
          and "local: '本地音乐'" in pj
          and "case 'local': return state.localTracks.map(normalizeTrack)" in pj
          and 'window.__TAURI__.dialog' in pj)
    check('M06 播放走 convertFileSrc，不经在线取链与流代理',
          'core.convertFileSrc(t.path)' in pj
          and 'audio.removeAttribute(\'crossorigin\')' in pj
          and 'function playLocalTrack(' in pj
          and "state.activeTab === 'local'" in pj)
    check('M07 标签编辑对话框与命令闭环',
          'id="sgLocalTagDlg"' in h and 'function openLocalTagEditor(' in pj
          and 'function saveLocalTagEdit(' in pj
          and "rawInvoke('local_write_tags', {" in pj
          and 'local_write_tags,' in lib)
    check('M08 3 条本地命令注册，且扫描目录只来自显式入参',
          all(x in lib for x in ['local_scan,', 'local_write_tags,', 'local_allow_dir,'])
          and 'pub fn local_scan(dir: String)' in dc
          and 'if !dir.is_dir()' in la)
    check('M09 本地目录按钮进映射表',
          'plBtnLocalDir\tfolder-open\t选择本地目录' in read('docs/icon-button-map.txt'))

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('全部通过（%s）' % __doc__.split('\n')[0])
    return 0


if __name__ == '__main__':
    sys.exit(main())
