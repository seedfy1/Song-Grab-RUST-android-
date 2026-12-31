#!/usr/bin/env python3
"""本轮交互改造的固化断言：防旧机制回潮、防新口径漂移。"""
import os
import re
import sys
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
os.chdir(APP)
PASS, FAIL = [], []


def read(rel):
    return (APP / rel).read_text(encoding='utf-8')


def check(name, cond, detail=''):
    (PASS if cond else FAIL).append(name)
    if not cond:
        print('FAIL', name, detail)


h = read('src/index.html')
pj = read('src/player.js')
mj = read('src/main.js')
css = read('src/icon-buttons.css')
mapping = read('docs/icon-button-map.txt')

# ---- A 移除单击选中机制与「用结果开播」 ----
check('A1 播放器选中状态与批量工具条已移除',
      'state.selected' not in pj and 'selectedTracks' not in pj
      and 'pl-selected-inline' not in h and 'plBtnAppendSelected' not in h
      and 'plBtnFavSelected' not in h and 'plBtnUnfavSelected' not in h)
check('A2 用结果开播按钮、机制与音符 symbol 一并移除',
      'plBtnSearchAndPlay' not in h and '用结果开播' not in h and 'ico-player' not in h
      and 'playFirst' not in pj and 'performSearch(true)' not in pj
      and 'async function performSearch()' in pj)
check('A3 主行只展示信息，右侧三角形直接播放该行',
      "play.className = 'sg-btn sg-btn-sm sg-icon-btn pl-row-play';" in pj
      and "if (id) playTrackFromList(id);" in pj
      and '点击选择／取消选择' not in pj
      and "btn.title = displayTrack(track) + ' · 点右侧三角形播放';" in pj)
check('A4 下载器自身的「单击选中候选」机制未被误删（与播放器是两套）',
      '单击选中候选，再次单击即确认' in h and '单击选中，再单击确认' in mj)

# ---- B 设置图标对齐 ----
check('B1 播放器设置按钮与下载器同为 sg-gear + 齿轮位图',
      re.search(r'id="plBtnSettings"[^>]*class="sg-gear"', h.replace('class="sg-gear" id="plBtnSettings"', 'id="plBtnSettings" class="sg-gear"')) is not None
      and '<img src="./assets/icon_gear_64.png" alt="设置">' in h
      and 'id="btnGear"' in h and h.count('class="sg-gear"') == 2
      and 'plBtnSettings' not in [l.split('\t')[0] for l in mapping.strip().split('\n')])

# ---- C 歌词：自动加载 + 逐字 LRC 清洗 ----
check('C1 手动「加载歌词」按钮已移除，改为切歌自动触发',
      'plBtnLyrics' not in h and "on('plBtnLyrics'" not in pj
      and 'scheduleLyrics();' in pj and 'function scheduleLyrics()' in pj
      and 'state.lyricsFor' in pj and 'state.lyricsToken' in pj)
check('C2 自动加载走既有 player_lyrics 命令，切歌用 token 防串台',
      "rawInvoke('player_lyrics', { id: t.id })" in pj
      and 'if (token !== state.lyricsToken) return;' in pj
      and 'state.lyricsFor === t.id' in pj)
check('C3 逐字 LRC 时间戳与元数据标签在显示层剥离',
      all(x in pj for x in ('function cleanLyrics(raw)',
                            r'const TIME = /\[\d{1,3}:\d{2}(?:[.:]\d{1,3})?\]/g;',
                            'line.replace(TIME, \'\')', 'cleanLyrics(text)'))
      and '只有时间标签' in pj)
check('C4 歌词占位文案改为自动加载，停止时不伪装已加载',
      '播放后自动加载歌词' in h and h.count('尚未加载歌词') == 0
      and pj.count('尚未加载歌词') == 0)

# ---- D 码率 ----
check('D1 候选 DTO 与曲目归一化都携带 bitrate',
      'bitrate: Number(song.bitrate) > 0 ? Number(song.bitrate) : 0,' in pj
      and 'bitrate: Number(t.bitrate) > 0 ? Number(t.bitrate) : 0,' in pj)
check('D2 条目显示码率，缺失如实标注「码率未知」',
      "Number(track.bitrate) + ' kbps'" in pj and '码率未知' in pj
      and "side.className = 'pl-row-side'" in pj)
check('D3 条目下载回填 SongDto.bitrate，不伪造',
      'bitrate: Number(t.bitrate) || 0' in pj and 'size: 0' in pj)

# ---- E 心形收藏合并 ----
check('E1 两个星形按钮与 symbol 已删，合并为单一心形 toggle',
      'ico-star' not in h and 'plBtnFavCurrent' not in h and 'plBtnUnfavCurrent' not in h
      and 'id="plBtnFavToggle"' in h and 'ico-heart' in h
      and 'plBtnFavToggle\theart\t收藏当前' in mapping)
check('E2 空心 → 红色实心 → 空心的状态语义',
      '.sg-ico-btn.is-fav .sg-ico{fill:#E53935;stroke:#E53935}' in css
      and "btn.classList.toggle('is-fav', on)" in pj
      and "btn.setAttribute('aria-pressed', on ? 'true' : 'false')" in pj
      and "setIcoLabel(btn, on ? '取消收藏当前' : '收藏当前')" in pj)
check('E3 收藏当前用同一 toggle 按 favoriteIds 判断增/删',
      'function toggleFavoriteCurrent()' in pj
      and 'await favoriteCurrent(state.favoriteIds.has(t.id));' in pj
      and "on('plBtnFavToggle', 'click', toggleFavoriteCurrent);" in pj)

# ---- F 条目下载/收藏图形按钮 ----
check('F1 每行新增下载与收藏两个图形按钮（与播放按钮同组、不嵌套）',
      all(x in pj for x in ("mkIco('pl-row-fav', 'heart'", "mkIco('pl-row-dl', 'row-save'",
                            "mkIco('pl-row-add', 'collection-add'",
                            "actions.appendChild(dl); actions.appendChild(add); actions.appendChild(fav); actions.appendChild(play);",
                            "wrap.appendChild(actions);"))
      and 'ico-row-save' in h and 'ico-download' not in h)
check('F2 按钮可访问名、data-tip 与事件委托齐全',
      all(x in pj for x in ("b.setAttribute('aria-label', text)", 'b.dataset.tip = text',
                            "e.target.closest('.pl-row-dl')", "e.target.closest('.pl-row-fav')"))
      and "on('plList', 'click', e => {" in pj)
check('F3 条目下载复用既有 start_download + picks 精确通道，零新增命令',
      all(x in pj for x in ("rawInvoke('start_download', {", "picks: [{ input, song: toSongDto(track) }]",
                            'function toSongDto(t)', 'function sourceOptionsForDownload()'))
      and 'start_download' in mj)

# ---- G 追加：一键播放 ----
check('G1 按钮文案/tooltip/图标为「一键播放」',
      'data-tip="一键播放"' in h and 'aria-label="一键播放"' in h
      and '<span class="sg-sr">一键播放</span>' in h
      and 'plBtnPlaySelected\tplay\t一键播放' in mapping
      and '播放所选列表' not in h and '播放所选列表' not in pj)
check('G2 生效范围仅搜索结果/播放队列/我的收藏三个列表',
      "const PLAY_ALL_TABS = ['results', 'queue', 'favorites'];" in pj
      and "playAllBar.hidden = !['results', 'queue', 'favorites'].includes(state.activeTab);" in pj
      and 'id="plPlayAllBar"' in h and '一键播放仅在搜索结果、播放队列、我的收藏中生效' in pj)
check('G3 功能为当前列表全部候选项整队播放，从第 1 首开始',
      'function playAllInCurrentList()' in pj
      and 'return startQueue(rows.slice(), 0);' in pj
      and 'const rows = currentListTracks();' in pj
      and "on('plBtnPlaySelected', 'click', playAllInCurrentList);" in pj)
check('G4 自建歌单保留独立「播放选中歌单」入口，不被一键播放替代',
      'id="plBtnPlayPlaylist"' in h and 'function playActivePlaylist()' in pj)
check('G5 快捷键 D 下一首 / A 上一首（替换 N / B）',
      "{ code: 'KeyD'" in pj and "action: 'next'" in pj
      and "{ code: 'KeyA'" in pj and "action: 'previous'" in pj
      and "case 'next': loadNextFromBackend(true);" in pj and "case 'previous': handlePrevious();" in pj
      and 'KeyN:' not in pj and 'KeyB:' not in pj and "'KeyN'" not in pj and "'KeyB'" not in pj)

# ---- H 频谱静音 / 详情页唱片旋转回归 ----
pcs = read('src/player.css')
proxy_rs = read('src-tauri/src/l1/stream_proxy.rs')
check('H1 走本机代理的音频在设置 src 前以 CORS 匿名模式加载',
      "if (state.streamBase && state.streamToken) audio.crossOrigin = 'anonymous';\n"
      "  else audio.removeAttribute('crossorigin');" in pj
      and "audio.src = toPlayableUrl(resolved.value.url);" in pj
      and pj.index("audio.crossOrigin = 'anonymous'") < pj.index("audio.src = toPlayableUrl(resolved.value.url);"))
check('H2 本机代理响应统一允许跨源媒体读取，Web Audio 不再输出静音',
      's.push_str("Access-Control-Allow-Origin: *\\r\\n");' in proxy_rs
      and 'fn status_responses_allow_cross_origin_audio()' in proxy_rs
      and 'write_status(&mut server, 206, "Partial Content"' in proxy_rs)
check('H3 创建音频处理图时恢复被浏览器暂停的 AudioContext',
      "const ctx = new AC();\n  state.audioCtx = ctx;\n  if (ctx.state === 'suspended') ctx.resume().catch(() => {});\n  const src = ctx.createMediaElementSource(audio);" in pj)
check('H4 播放时旋转可见的圆形封面与黑胶底盘、暂停时停止、reduce 只降速不停转',
      'box-shadow:0 8px 26px rgba(0,0,0,.4);animation:pl-vinyl-spin 9s linear infinite;animation-play-state:paused}' in pcs
      and '#playerView.is-playing .pl-vinyl-disc,#playerView.is-playing #plDetailCover{animation-play-state:running}' in pcs
      and 'animation-duration:36s' in css
      and '.pl-detail-cover,.pl-detail *{animation:none!important' not in css
      and 'WCAG 2.2.2' in css and 'animation-play-state' in css)

# ---- I 播放器界面：控制台、当前播放封面、极简合集与右键菜单 ----
check('I1 控制台不受卡片材质定位覆盖，常态可折叠并保留右下紧凑控制组',
      '#playerView > #plDock.sg-pl-dock{' in pcs and 'position:fixed!important;' in pcs
      and '#plDock.is-collapsed .pl-dock-body{display:none}' in pcs
      and 'id="plDockBody"' in h and 'id="plBtnDockToggle"' in h
      and 'function setDockCollapsed(' in pj and "on('plBtnDockToggle', 'click'" in pj
      and 'class="pl-control-group pl-volume-speed-group"' in h)
check('I2 左栏「当前播放」显示当前曲目封面，无封面时回退音符',
      'id="plSelectedCover"' in h and 'id="plSelectedCoverFallback"' in h
      and 'function syncCurrentCover(t)' in pj and 'syncCurrentCover(t);' in pj)
check('I3 歌单与收藏夹共用回退：自定义封面 → 第一首歌封面 → 音符占位',
      'function collectionCover(holder)' in pj and 'coverOf(holder && holder.cover) || firstTrackCover(holder)' in pj
      and 'const src = collectionCover(p);' in pj and 'const src = collectionCover(f);' in pj)
check('I4 歌单/收藏夹面板只留右上＋，新建与编辑在独立弹窗内保存',
      all(x in h for x in ('id="plCollectionDlg"', 'id="plPlaylistForm"', 'id="plFolderForm"',
                           'id="plBtnSaveCollection"', 'id="plBtnCancelCollection"'))
      and all(x in pj for x in ('function openCollectionDialog(mode, opts = {})', 'async function saveCollectionDialog()',
                                'collection_folder_rename', 'collection_folder_set_cover', 'playlist_create_with')))
check('I5 歌单/收藏夹/导航支持右键菜单，危险动作需确认且默认收藏夹不可删',
      all(x in pj for x in ('function openCollectionContextMenu(', 'function openPlaylistContextMenu(',
                            'function openFolderContextMenu(', 'function openCollectionNavMenu(',
                            "on('plMyPlaylists', 'contextmenu'", "on('plFolderGrid', 'contextmenu'",
                            "['plBtnCreatePlaylist', 'plNavPlaylists']", '默认收藏夹不可删除',
                            '确定删除歌单「', 'pl-context-danger'))
      and '.pl-context-danger{color:#C62828}' in pcs)
check('I6 弹窗支持 Esc、Tab 焦点循环与点击遮罩关闭',
      'function handleCollectionDialogKey(e)' in pj and "on('plCollectionDlg', 'keydown', handleCollectionDialogKey)" in pj
      and "on('plCollectionDlg', 'pointerdown', e => { if (e.target === e.currentTarget) closeCollectionDialog(); })" in pj
      and re.search(r"if \(e\.key === 'Escape'\) \{\s*e\.preventDefault\(\); e\.stopPropagation\(\);", pj) is not None
      and 'body:has(#plCollectionDlg:not([hidden])){overflow:hidden}' in pcs)

print(f'\n本轮交互改造断言: {len(PASS)} PASS / {len(FAIL)} FAIL')
for f in FAIL:
    print('  -', f)
sys.exit(1 if FAIL else 0)
