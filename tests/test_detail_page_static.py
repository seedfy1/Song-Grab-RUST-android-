#!/usr/bin/env python3
"""详情页与图形按钮复查的固化断言：防旧图标回潮、防详情页回退。"""
import re
import sys
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
PASS, FAIL = [], []


def read(rel):
    return (APP / rel).read_text(encoding='utf-8')


def check(name, cond, detail=''):
    (PASS if cond else FAIL).append(name)
    if not cond:
        print('FAIL', name, detail)


h = read('src/index.html')
pj = read('src/player.js')
css = read('src/icon-buttons.css')
mapping = read('docs/icon-button-map.txt').strip().split('\n')

# ---- A 图形按钮复查结论 ----
btns = re.findall(r'<button\b[^>]*class="[^"]*\bsg-ico-btn\b[^>]*\bid="([\w-]+)"', h)
syms = re.findall(r'<symbol id="ico-([\w-]+)"', h)
uses = re.findall(r'<use href="#ico-([\w-]+)"', h)
map_rows = [l.split('\t') for l in mapping]
check('A1 59 个图形按钮、38 个 symbol、映射表 59 行一一对应',
      len(btns) == 59 and len(set(btns)) == 59 and len(syms) == 38
      and len(map_rows) == 59 and set(r[0] for r in map_rows) == set(btns))
check('A2 全部静态 use 已定义，且无近似重复的 download',
      not (set(uses) - set(syms)) and 'ico-download' not in h and 'download' not in syms)
orphan = set(syms) - set(uses)
check('A3 无静态引用 symbol 仅 2 个动态切换项（chevron-down 已用于常态控制台折叠）',
      orphan == {'row-save', 'volume-off'}, str(orphan))
check('A4 映射表图标全部有定义（folder-plus 失真已修）',
      all(r[1] in syms or r[1] in ('ball', 'play / pause') for r in map_rows))
check('A5 跨语义错配已拆：封面/上传有专属图标',
      all(x in h for x in ('id="ico-image"', 'id="ico-image-up"'))
      and 'id="plBtnCoverFromTrack"' in h and '#ico-image"' in h
      and '#ico-data"' in h and 'id="plBtnMpris"' in h)
check('A6 主体两视图无漏替换文字动作按钮（弹窗/选项/明令还原项按范围保留）',
      'id="plBtnOpenDetail"' in h and 'id="btnGear"' in h
      and '<button class="sg-btn sg-btn-sm" id="btnOpenOut" type="button">打开保存目录</button>' in h
      and '<button class="sg-btn sg-btn-sm" id="btnBrowse" type="button">浏览</button>' in h)
# 本轮新增的 .pl-chips .sg-qopt.on::after 只改材质反射贴图透明度（无 content），
# 不是 tooltip；断言收紧为「无图形按钮伪元素 tooltip、无任何带 content 的 ::after 提示」。
_css_rules = re.sub(r'/\*[\s\S]*?\*/', '', css)
check('A7 tooltip 仍走 body 层浮层，未回到伪元素（无 ::after 提示）',
      '.sg-ico-btn::after' not in _css_rules and 'content:attr(data-tip)' not in _css_rules
      and not re.search(r'::after\s*\{[^}]*content:(?!"")[^;}]+', _css_rules)
      and 'sgIcoTip' in read('src/main.js'))

# ---- B 详情页结构与可访问性 ----
check('B1 APG Dialog(Modal)：role/aria-modal/aria-labelledby/aria-describedby',
      all(x in h for x in ('id="plDetailPage" role="dialog"', 'aria-modal="true"',
                           'aria-labelledby="plDetailTitle"', 'aria-describedby="plDetailSub"')))
check('B2 打开后只显示歌词与元数据：封面 + 元数据 dl + 歌词区',
      all(x in h for x in ('id="plDetailCover"', 'id="plDetailMeta"', 'id="plDetailLyrics"',
                           'id="plMetaBitrate"', 'id="plMetaQueue"'))
      and 'id="plQuery"' not in h[h.index('id="plDetailPage"'):h.index('id="plDetailPage"') + 6000])
check('B3 控制栏折叠：aria-expanded / aria-controls / chevron 双向',
      all(x in h for x in ('id="plBtnDetailDockToggle"', 'aria-expanded="false"', 'aria-controls="plDock"',
                           'id="plDock"', 'id="plDetailDockHost"'))
      and all(x in pj for x in ('function setDetailDockOpen(', 'function moveDockIntoDetail(',
                                'function restoreDock(', '#ico-chevron-down')))
check('B4 Esc 关闭、焦点圈定与焦点返回',
      all(x in pj for x in ("e.key === 'Escape'", 'function trapDetailFocus(',
                            'DETAIL_FOCUSABLE', 'state.detailTrigger', 'back.focus()')))
check('B5 歌词双写同源，不做二次解析',
      all(x in pj for x in ('function setLyricsText(', "byId('plLyrics'), b = byId('plDetailLyrics')",
                            'setLyricsText(clean ||'))
      and "const box = byId('plLyrics')" not in pj)
check('B6 元数据字段口对齐 MediaMetadata / MPRIS Metadata，不伪造',
      all(x in pj for x in ('function updateDetailMeta(', "setMeta('plMetaArtist'", "setMeta('plMetaBitrate'",
                            '码率未知', '未解析', 'function updateDetailDockInfo(')))
check('B7 封面氛围底复用既有代理 URL，不引入取色库',
      'playableCoverUrl(t.cover)' in pj and '.pl-detail-bg' in css
      and '.pl-detail-shade' in css)
check('B8 深浅主题、reduced-motion、forced-colors 降级齐全',
      all(x in css for x in ('html[data-theme="light"] .pl-detail', 'prefers-reduced-motion',
                             'forced-colors: active', 'mask-image:linear-gradient(180deg')))

print(f'\n详情页与图标复查断言: {len(PASS)} PASS / {len(FAIL)} FAIL')
for f in FAIL:
    print('  -', f)
sys.exit(1 if FAIL else 0)
