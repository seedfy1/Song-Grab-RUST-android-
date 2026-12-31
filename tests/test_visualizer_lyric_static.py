#!/usr/bin/env python3
"""本轮静态断言：桌面歌词浮窗修复、音乐可视化（图6）、APG Combobox 材质统一、
详情页控制台可点性与 tooltip、唱片旋转/唱针层级。

权威口径：MDN animation-play-state、MDN Web Audio Visualizations、
W3C WAI-ARIA APG Combobox/Dialog、CSS Vinyl Player 与 repeating-conic-gradient
环形刻度社区实现、Tauri v2 WebviewWindowBuilder::initialization_script、
WCAG 2.2.2 / 1.4.11。
"""
import re
import sys
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def read(p):
    return (_APP / p).read_text(encoding='utf-8')


def main():
    hh = read('src/index.html')
    pj = read('src/player.js')
    mj = read('src/main.js')
    ic = read('src/icon-buttons.css')
    pc = read('src/player.css')
    dc = read('src-tauri/src/l5/desktop_commands.rs')
    doc = read('docs/音乐可视化与桌面歌词修复说明.md')
    mp = read('docs/icon-button-map.txt').strip().split('\n')

    # ---- A 桌面歌词浮窗：「滚木」正解 ----
    check('A1 Rust 用 initialization_script 注入窗口标记，不单靠 URL hash',
          '.initialization_script("window.__SG_DESKTOP_LYRIC__ = true;")' in dc
          and 'WebviewUrl::App("/index.html#desktop-lyric"' in dc)
    check('A2 前端首信注入标记、hash 仅兜底',
          "return window.__SG_DESKTOP_LYRIC__ === true || window.location.hash === '#desktop-lyric';" in pj
          and 'function isDesktopLyricWindow()' in pj)
    check('A3 歌词窗口整条 html/body 链透明，壁纸伪元素与材质层不露白底',
          "document.documentElement.classList.add('is-lyric-window');" in pj
          and 'html.is-lyric-window,html.is-lyric-window body{background:transparent!important}' in ic
          and 'html.is-lyric-window body::before,html.is-lyric-window body::after{display:none!important}' in ic
          and 'body.is-lyric-window #app' in ic or 'html.is-lyric-window #app' in ic)
    check('A4 歌词按行推送，index 对应行号（不再推无换行的 textContent 串）',
          "const lines = Array.isArray(state.lyricLines) ? state.lyricLines.map(x => x && x.text).filter(Boolean) : [];" in pj
          and "lines.length ? lines.join('\\n')" in pj
          and 'index: lines.length ? Number(state.lyricIdx) : -1' in pj)
    check('A5 创建握手：浮窗主动请求重放、主窗口监听并回推',
          "ev.emit('sg-lyric-request', {})" in pj
          and "ev.listen('sg-lyric-request', () => pushDesktopLyrics())" in pj
          and "ev.listen('sg-lyric-push'" in pj)
    check('A6 拖动为 document 级 pointerdown 委托、排除按钮、失败可见上报、touch-action:none',
          "document.addEventListener('pointerdown', e => {" in pj
          and "if (!hit || e.target.closest('button')) return;" in pj
          and "rawInvoke('desktop_lyric_drag', {})" in pj
          and 'lyricDiag(diagBase' in pj
          and '.sg-desktop-lyric{background:transparent!important;touch-action:none}' in ic)
    check('A7 Rust 桌面歌词窗口仍为透明、无边框、置顶，不抢焦点',
          '.transparent(true)' in dc and '.decorations(false)' in dc
          and '.always_on_top(true)' in dc and '不强制 set_focus' in dc)

    # ---- B 音乐可视化：按钮、图标、全屏形态 ----
    check('B1 按钮名改为「音乐可视化」且为图形按钮（波形几何代替文字）',
          'id="plBtnSpectrum" data-tip="音乐可视化"' in hh
          and 'aria-label="音乐可视化"' in hh
          and 'class="sg-btn sg-btn-sm sg-ico-btn"' in hh.split('id="plBtnSpectrum"')[0][-200:]
          and '<use href="#ico-visualizer">' in hh
          and 'id="ico-visualizer"' in hh)
    check('B2 波形 symbol 遵循 2px 描边 / round caps / currentColor / 24 网格',
          bool(re.search(r'<symbol id="ico-visualizer" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10v4M7\.5 6v12M12 3v18M16\.5 7v10M21 10v4"/></g></symbol>', hh)))
    check('B3 映射表登记新按钮与可视化关闭按钮',
          'plBtnSpectrum\tvisualizer\t音乐可视化' in mp
          and 'sgVizClose\tback\t返回常态' in mp)
    check('B4 可视化全屏层含氛围底、环绕刻度、旋转唱片、大字歌词与 APG Dialog',
          all(x in hh for x in ('id="sgVisualizer"', 'role="dialog" aria-modal="true"',
                                'class="sg-viz-bg"', 'class="sg-viz-ticks"', 'class="sg-viz-disc"',
                                'id="sgVizLyrics"', 'id="sgVizClose"')))
    check('B5 声纹环改 canvas per-bin 径向 bar，环带在唱片之外且层级高于 disc',
          '<canvas class="sg-viz-ticks" id="sgVizTicks"' in hh
          and '.sg-viz-ticks{position:absolute;inset:0;width:100%;height:100%' in ic
          and 'pointer-events:none;z-index:2;' in ic
          and 'const VIZ_BARS = 120' in pj
          and 'function vizDrawTicks()' in pj and 'function vizBuildBinMap(binCount)' in pj
          and 'Math.pow(usable, k / VIZ_BARS)' in pj
          and 'r0 = size * 0.44' in pj
          and 'var(--viz-energy,0)' in ic)
    check('B6 唱片旋转用 animation-play-state，暂停保持角度（MDN 语义）',
          'animation:pl-vinyl-spin 12s linear infinite;animation-play-state:paused' in ic
          and '#playerView.is-playing .sg-viz-disc,.sg-visualizer.is-playing .sg-viz-disc{animation-play-state:running}' in ic
          and 'will-change:transform' in ic)
    check('B7 能量取自 AnalyserNode.getByteFrequencyData per-bin 数据，不伪造频谱',
          'new Uint8Array(bins)' in pj and 'bins = state.analyser.frequencyBinCount' in pj
          and 'state.analyser.getByteFrequencyData(data)' in pj
          and 'vizBands[k] = prev + (raw - prev) * (raw > prev ? VIZ_ATTACK : VIZ_DECAY)' in pj
          and 'const VIZ_ATTACK = 0.45, VIZ_DECAY = 0.12' in pj
          and "page.style.setProperty('--viz-energy'" in pj
          and 'function vizDrawStaticTicks()' in pj and "page.setAttribute('data-viz-state', 'static')" in pj
          and 'function startVisualizerEnergy()' in pj and 'function stopVisualizerEnergy()' in pj)
    check('B8 点击切换常态↔可视化，Esc 关闭并焦点返回',
          "on('plBtnSpectrum', 'click', () => toggleVisualizer())" in pj
          and "on('sgVizClose', 'click', () => toggleVisualizer(false))" in pj
          and "if (state.visualizer) { toggleVisualizer(false); return; }" in pj
          and 'if (btn) btn.focus();' in pj)
    check('B9 大字歌词同源、增量高亮+布局坐标位移、透视景深、封面氛围底同步',
          'function paintVisualizerLyrics()' in pj
          and 'if (sig !== vizLyricSig)' in pj
          and 'el.classList.toggle(\'on\', i === idx)' in pj
          and "el.style.setProperty('--viz-depth'" in pj
          and "el.style.setProperty('--viz-scale'" in pj
          and "el.style.setProperty('--viz-fade'" in pj
          and 'const S = track.offsetTop - box.offsetTop' in pj
          and 'const A = active.offsetTop + active.offsetHeight / 2' in pj
          and '--viz-shift' in pj and 'paintVisualizerLyrics();' in pj
          and 'perspective:900px;perspective-origin:72% 38%' in ic
          and 'scale(var(--viz-scale,1)) rotate(var(--viz-rot,-4.5deg))' in ic
          and "el.style.setProperty('--viz-rot'" in pj and 'const VIZ_ROT = 4.5' in pj
          and '--viz-rot-on' not in pj
          and 'function syncVisualizerMeta()' in pj and 'function vizTitleMarkup(title)' in pj
          and "bg.style.backgroundImage = cover" in pj)
    check('B10 reduce 降速去过渡而非停转（WCAG 2.2.2 G4）、小 canvas 频谱不再常态展示',
          'animation-duration:36s' in ic
          and '.sg-viz-disc,#playerView.is-playing .sg-viz-disc{animation:none!important}' not in ic
          and '.sg-viz-track,.sg-viz-line{transition:none}' in ic
          and 'WCAG 2.2.2 充分技术 G4' in ic
          and '<canvas class="pl-spectrum" id="plSpectrum"' in hh and 'aria-label="音频频谱" hidden></canvas>' in hh
          and 'canvas.hidden = false' not in pj)

    # ---- C APG Combobox 材质统一 ----
    check('C1 全仓 4 个原生 select 已替换为 role=combobox + listbox',
          '<select' not in hh
          and hh.count('role="combobox"') == 4
          and hh.count('role="listbox"') == 4
          and all(x in hh for x in ('id="plEqPreset"', 'id="plSleepTimer"',
                                    'id="srcCookieSel"', 'id="qrSourceSel"',
                                    'id="plEqPresetList"', 'id="plSleepTimerList"'))
          and 'function fillComboboxList(' in mj
          and "fillComboboxList(cookieSel," in mj and 'fillComboboxList(qrSel,' in mj
          and 'cookieSel.dataset.value' in mj and 'qrSel.dataset.value' in mj)
    check('C2 玻璃材质与主题变量统一，弹层不再由 OS 白底渲染',
          '.sg-combobox-btn{' in ic and 'backdrop-filter:var(--sg-glass-blur)' in ic
          and 'background:var(--sg-surface)' in ic
          and 'background:var(--sg-fallback)' in ic
          and '@media (forced-colors: active)' in ic)
    check('C3 APG 键盘与焦点语义',
          all(x in pj for x in ('function initComboboxes()', "e.key === 'Escape'",
                                "e.key === 'ArrowDown' || e.key === 'ArrowUp'",
                                "closeCombobox(box, true)", 'aria-activedescendant',
                                "new CustomEvent('sg-combobox-change'"))
          and 'aria-haspopup="listbox"' in hh)
    check('C4 选中值回写与既有音效/定时逻辑接线',
          'function setComboboxValue(' in pj
          and "setComboboxValue('plEqPreset', state.eqPreset);" in pj
          and "setComboboxValue('plSleepTimer', '0');" in pj
          and "if (d.id === 'plEqPreset')" in pj and "else if (d.id === 'plSleepTimer')" in pj)

    # ---- D 详情页按钮可点性与 tooltip ----
    check('D1 控制台选项改 document 级事件委托，节点搬移/重渲染不丢绑定',
          "document.addEventListener('click', e => {" in pj
          and "e.target.closest('.pl-rate')" in pj and "e.target.closest('.pl-repeat')" in pj
          and "document.querySelectorAll('#playerView .pl-rate').forEach(b => b.addEventListener('click'" not in pj
          and "document.querySelectorAll('#playerView .pl-repeat').forEach(b => b.addEventListener('click'" not in pj)
    check('D2 body 层 tooltip 委托覆盖选项按钮与 combobox，仍移除 title 避免双份',
          "const TIP_SEL = '.sg-ico-btn, .sg-qopt[data-tip], .sg-combobox-btn[data-tip]';" in mj
          and '$$(TIP_SEL.split' in mj and "removeAttribute('title')" in mj)
    check('D3 控制台层级明确高于歌词区，避免被蒙版/半透明层拦截',
          '.pl-detail-dockhost{position:relative;z-index:3}' in ic
          and '.pl-detail-body{position:relative;z-index:1}' in ic
          and '.pl-detail-inner{z-index:2}' in ic)
    check('D4 焦点圈定不再依赖 offsetParent（无布局环境 first/last 不漂移）',
          '!el.hidden && !el.disabled' in pj and 'el.offsetParent !== null' not in pj)

    # ---- E 唱片/唱针 ----
    check('E1 详情页封面与沟纹环同步旋转，暂停保持角度',
          'animation:pl-vinyl-spin 12s linear infinite;animation-play-state:paused' in ic
          and '.pl-detail.is-playing .pl-detail-cover #plDetailCover{animation-play-state:running}' in ic
          and '.pl-detail.is-playing .pl-detail-cover .pl-vinyl-disc{animation-play-state:running}' in ic)
    check('E2 唱针 z-index 高于封面、收在卡内、播放落到外沿，且不吃指针事件',
          '.pl-detail-cover .pl-vinyl-tonearm{' in ic and 'z-index:4' in ic
          and 'height:32%' in ic and 'transform:rotate(-30deg)' in ic
          and 'transform:rotate(-11deg)' in ic and 'pointer-events:none' in ic)
    check('E3 相位同步覆盖详情页与可视化层，不重建 animation',
          "const viz = byId('sgVisualizer');" in pj
          and "if (viz) viz.classList.toggle('is-playing', playing);" in pj
          and 'style.animation' not in pj)

    # ---- F 文档 ----
    check('F1 说明文档登记权威依据、B站链接需登录的事实与信息不足边界',
          all(x in doc for x in ('MDN', 'WAI-ARIA', 'APG', 'Tauri', '登录', '信息不足',
                                '音乐可视化', '桌面歌词', '唱针', 'animation-play-state')))

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('可视化/歌词/材质静态断言全部通过（%d 项）' % len(PASS))
    return 0


if __name__ == '__main__':
    sys.exit(main())
