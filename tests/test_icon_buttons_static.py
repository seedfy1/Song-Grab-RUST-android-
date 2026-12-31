#!/usr/bin/env python3
"""图形按钮静态断言：结构、可访问名、图标引用、主题/无障碍 CSS、动态文字同步。"""
import re
import sys
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
SRC = _APP / 'src'
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)) if (detail and not cond) else ''))


def read(rel):
    return (_APP / rel).read_text(encoding='utf-8')


def main():
    h = read('src/index.html')
    css = read('src/icon-buttons.css')
    mjs = read('src/main.js')
    pjs = read('src/player.js')
    doc = read('docs/ICON_BUTTONS.md')
    mapping = [l.split('\t') for l in read('docs/icon-button-map.txt').strip().split('\n')]

    # ---- I1 结构：59 个图形按钮，id/文字与映射表一致 ----
    btn_re = re.compile(r'(<button\b[^>]*class="[^"]*\bsg-ico-btn\b[^"]*"[^>]*>)([\s\S]*?)(</button>)')
    btns = btn_re.findall(h)
    ids = [re.search(r'\bid="([\w-]+)"', t).group(1) for t, _, _ in btns]
    check('I1 图形按钮 59 个且 id 无重复', len(btns) == 59 and len(set(ids)) == 59)
    map_ids = [r[0] for r in mapping]
    check('I1b 映射表与 HTML 按钮一一对应', set(ids) == set(map_ids) and len(map_ids) == 59)

    # ---- I2 可访问名与图标语义 ----
    bad = []
    for tag, inner, _ in btns:
        bid = re.search(r'\bid="([\w-]+)"', tag).group(1)
        label = dict((r[0], r[2]) for r in mapping)[bid]
        ok = ('aria-label="' + label + '"' in tag and 'title="' + label + '"' in tag
              and 'data-tip="' + label + '"' in tag
              and '<span class="sg-sr">' + label + '</span>' in inner
              and ('<svg class="sg-ico' in inner or '<img class="sg-ico-img"' in inner)
              and ('aria-hidden="true" focusable="false">' in inner
                   or '<img class="sg-ico-img"' in inner)
              and 'type="button"' in tag)
        if not ok:
            bad.append(bid)
    check('I2 每个图形按钮有 aria-label/title/data-tip/sr 文本/aria-hidden 图标', not bad, str(bad))

    syms = set(re.findall(r'<symbol id="ico-([\w-]+)"', h))
    uses = set(re.findall(r'<use href="#ico-([\w-]+)"', h))
    check('I2b sprite 38 个 symbol，全部 use 引用已定义', len(syms) == 38 and not (uses - syms))
    check('I2c 每个 symbol 用 currentColor 描边（随明暗/主题/高对比换色）',
          h.count('stroke="currentColor"') == len(syms))
    check('I2d volume-off 由 player.js 动态切换（非静态 use）',
          'volume-off' in syms and 'volume-off' not in uses and '#ico-volume-off' in pjs)
    check('I2e 主按钮沿用主题小球位图 ball_icon.png',
          '<img class="sg-ico-img" src="./assets/ball_icon.png" alt="" aria-hidden="true" />' in h
          and 'sg-ball-start' in h and 'sg-ball-start' in mjs)

    # ---- I3 保留原有契约 ----
    old = """['复制结果', 'btnCopyResult']"""
    check('I0 图2 两个文件夹按钮已还原为文字按钮',
          '<button class="sg-btn sg-btn-sm" id="btnOpenOut" type="button">打开保存目录</button>' in h
          and '<button class="sg-btn sg-btn-sm" id="btnBrowse" type="button">浏览</button>' in h
          and 'id="ico-folder"' not in h and 'href="#ico-folder"' not in h)
    check('I3 右键菜单文字映射未改', old in mjs and "['复制失败清单', 'btnCopyFailed']" in mjs)
    check('I3b 折叠/视图切换/事件绑定未改',
          "bindFold('btnFoldResult', 'bodyResult', 'cardResult', '结果区')" in mjs
          and "byId('downloadView')" in pjs and "byId('playerView')" in pjs
          and "on('btnJumpPlayer'" in pjs and "on('btnBackDownload'" in pjs)
    for bid in ['btnTrial', 'btnStart', 'plBtnPlay', 'plBtnPrev', 'plBtnNext', 'btnGear']:
        check('I3c 保留 ' + bid, 'id="' + bid + '"' in h)
    check('I3d 独立样式表在 style.css / player.css 之后加载',
          h.index('./style.css') < h.index('./player.css') < h.index('./icon-buttons.css'))
    check('I3e 不改 style.css 与 player.css（生成产物）',
          'sg-ico-btn' not in read('src/style.css') and 'sg-ico-btn' not in read('src/player.css'))

    # ---- I4 动态文字写入点 ----
    check('I4 bindFold 改为 setIconButtonLabel（不再覆盖 <svg>）',
          'setIconButtonLabel(btn, (folded' in mjs and 'btn.textContent' not in mjs)
    check('I4b player.js 静音/随机改为 setIcoLabel',
          "setIcoLabel(mute, state.muted" in pjs and "setIcoLabel(sh, '随机：" in pjs
          and 'mute.textContent' not in pjs and 'sh.textContent' not in pjs)
    check('I4c toggle 型按钮保留 aria-pressed',
          pjs.count("setAttribute('aria-pressed'") >= 2)

    # ---- I5 权威规范落点 ----
    check('I5 WCAG 2.5.8 目标尺寸 ≥24×24（本包 32/36/48）',
          all(x in css for x in ('min-width:32px', 'min-height:32px', 'min-width:36px',
                                 'min-width:48px', 'min-height:48px')))
    check('I5b tooltip 提升到 body 层 fixed 浮层，hover 与键盘 focus 都可达',
          'initIconTooltips()' in mjs and "initIconTooltips();" in mjs
          and "sg-ico-tip" in css and "position:fixed" in css
          and "role='tooltip'" not in mjs and "'role', 'tooltip'" in mjs
          and 'focusin' in mjs and ':focus-visible' in css)
    check('I5c sr-only 可访问名实现（CSS 生成内容不再用于 tooltip 与命名）',
          '.sg-sr{' in css and 'clip-path:inset(50%)' in css
          and 'content:attr(data-tip)' not in css and 'data-tip' in css)
    check('I5d prefers-reduced-motion / forced-colors 降级',
          '@media (prefers-reduced-motion: reduce)' in css and '@media (forced-colors: active)' in css)
    check('I5e 棱光档方向性边缘光，仅 data-material=rimlit 生效',
          'html[data-material="rimlit"] .sg-ico-btn' in css
          and 'html[data-theme="dark"][data-material="rimlit"]' in css
          and css.count('data-material="rimlit"') >= 3
          and 'forced-colors' in css)

    # ---- I6 范围与如实标注 ----
    check('I6 两个模式各有图形按钮且账号登录合入统一折叠框',
          h.index('id="downloadView"') < h.index('sg-ico-btn') < h.index('id="playerView"')
          and 'btnImportSourceCookie' in h and '导入该源 Cookie' in h)
    check('I6b 选项/数值型控件保留文字（不把必要信息藏进 tooltip）',
          all(x in h for x in ('0.5×', '磨砂玻璃', '棱光 · Rimlit Material', '搜索结果', '单曲循环')))
    check('I6c 文档列出权威资料与信息不足边界',
          all(x in doc for x in ('WAI-ARIA', 'WCAG 2.2', 'MDN', 'Material Design',
                                 'Nielsen Norman', '信息不足')))
    check('I6d 文档写明未替换项与 tooltip 裁剪限制',
          '未替换' in doc and '裁剪' in doc)

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), FAILS))
        sys.exit(1)
    print('全部通过（%d 项图形按钮静态断言）' % len(PASS))


if __name__ == '__main__':
    main()
