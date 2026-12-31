#!/usr/bin/env python3
"""图标现代化固化断言：Lucide 统一口径 + Material FILL 状态轴 + 红心 CSS 修复。"""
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
css = read('src/icon-buttons.css')
_found = re.findall(r'<symbol id="ico-([\w-]+)" viewBox="([\d ]+)">([\s\S]*?)</symbol>', h)
sprites = {k: body for k, _vb, body in _found}
viewboxes = {k: vb for k, vb, _body in _found}
syms = re.findall(r'<symbol id="ico-([\w-]+)"', h)
uses = set(re.findall(r'<use href="#ico-([\w-]+)"', h))

# ---- A Lucide 统一口径 ----
check('A1 38 个 symbol 仍全部定义、静态 use 无断链、viewBox 均 24×24',
      len(syms) == 38 and not (uses - set(syms))
      and all(v == '0 0 24 24' for v in viewboxes.values()))
check('A2 全库锁死 2px 描边（Lucide #3 / Apple HIG 同 stroke weight）',
      h.count('stroke-width="2"') == 38 and 'stroke-width="1.7"' not in h
      and css.count('stroke-width:2') >= 2 and 'stroke-width:1.7' not in css)
check('A3 round caps / round joins 全覆盖',
      h.count('stroke-linecap="round"') == 38 and h.count('stroke-linejoin="round"') == 38)
check('A4 currentColor 描边随主题换色，38 个 symbol 各一次',
      h.count('stroke="currentColor"') == 38)
check('A5 圆角半径归一：≥8px 形状用 2，无历史 rx=2.5 残留',
      'rx="2.5"' not in h and 'rx="2"' in h)
check('A6 像素网格对齐：重画几何坐标只用整数或 .5（无三位小数 / 无贴边 M0/M24）',
      all(not re.search(r'\d\.\d{2,}', sprites[k]) and 'd="M0' not in sprites[k]
          and 'd="M24' not in sprites[k]
          for k in ('play', 'pause', 'stop', 'prev', 'next', 'sync', 'expand',
                    'volume', 'data', 'search', 'shuffle', 'link', 'refresh', 'skip')))

# ---- B 重画的 16 个几何 ----
FILLED = ['play', 'pause', 'stop', 'prev', 'next']
STROKED = ['refresh', 'sync', 'shuffle', 'link', 'data', 'search',
           'volume', 'volume-off', 'expand', 'skip']
check('B1 主传输族 5 个改实心（Material Symbols FILL 轴：filled = active/主操作）',
      all(sprites[k].startswith('<g fill="currentColor"') for k in FILLED))
check('B2 状态型与工具型保持描边；心形 <g> 不写 fill，交 .sg-ico 继承（SVG2 use shadow tree）',
      all(sprites[k].startswith('<g fill="none"') for k in STROKED)
      and sprites['heart'].startswith('<g stroke="currentColor"')
      and 'fill:none;stroke:currentColor' in css
      and '.sg-ico-btn.is-fav .sg-ico{fill:#E53935;stroke:#E53935}' in css)
check('B3 三角光学居中：play 用 8→19→8，视觉重心接近 12',
      'M8 5 19 12 8 19Z' in sprites['play'])
check('B4 pause 双柱间距 ≥2px（Lucide spacing）',
      'x="7"' in sprites['pause'] and 'x="14"' in sprites['pause'])
check('B5 高密度图标简化：sync 用双向箭头、shuffle 用标准交叉、refresh 用标准回环',
      '<path d="M4 8h16"/>' in sprites['sync']
      and sprites['sync'].count('<path') == 4
      and sprites['shuffle'].count('<path') == 5
      and sprites['refresh'].count('<path') == 4)
check('B6 语义现代化：link 三段链条、data 数据库、heart 平滑贝塞尔、expand 对角双箭头',
      '<path d="M8 12h8"/>' in sprites['link']
      and '<ellipse' in sprites['data']
      and 'c1.5-1.5 3-3.2 3-5.5' in sprites['heart']
      and 'M15 4h5v5' in sprites['expand'])
check('B7 skip 不与 next 近似重复：改双 chevron 前进（描边）',
      'm6 5 7 7-7 7' in sprites['skip'] and '<rect' not in sprites['skip'])
check('B8 音量族共享喇叭基础几何（Lucide #14 shared geometry）',
      '<path d="M11 5 6 9H3v6h3l5 4Z"/>' in sprites['volume']
      and '<path d="M11 5 6 9H3v6h3l5 4Z"/>' in sprites['volume-off'])

# ---- C 红心状态真实生效 ----
check('C1 红心 CSS 直接对 <g> 设色，绕过 presentation attribute 覆盖',
      '.sg-ico-btn.is-fav .sg-ico g{fill:#E53935;stroke:#E53935}' in css
      and '.sg-ico-btn.is-fav .sg-ico{fill:#E53935;stroke:#E53935}' in css)
check('C2 forced-colors 下同步降级到 Highlight',
      '  .sg-ico-btn.is-fav .sg-ico g{fill:Highlight;stroke:Highlight}' in css)
check('C3 主播放按钮既有 fill 覆盖规则未回退',
      '.pl-play-toggle .sg-ico g{fill:currentColor;stroke:none}' in read('src/player.css'))

print(f'\n图标现代化断言: {len(PASS)} PASS / {len(FAIL)} FAIL')
for f in FAIL:
    print('  -', f)
sys.exit(1 if FAIL else 0)
