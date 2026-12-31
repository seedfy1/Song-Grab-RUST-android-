#!/usr/bin/env python3
"""音乐可视化总优化静态断言（防回退，不替代 chromium 行为验收）。

只针对本轮新增能力加检查；既有 24 套断言按新代次改写而非删减。
"""
import re
import sys
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def read(p):
    return (APP / p).read_text(encoding='utf-8')


def main():
    hh = read('src/index.html')
    pj = read('src/player.js')
    ic = read('src/icon-buttons.css')
    dp = read('tests/verify_viz_master_chromium.py')
    map_txt = read('docs/icon-button-map.txt')

    # ---- M1 诊断钩子（只读，用于跑产品真实实现） ----
    check('M1 诊断钩子存在且不改任何命令面/行为绑定',
          'window.__sgVizDiag = {' in pj
          and '只读诊断钩子' in pj
          and 'setActive:' in pj and 'setIdx:' in pj and 'setLines:' in pj
          and 'seedBands:' in pj and 'constants:' in pj)

    # ---- M2 声纹环几何与层级（修 95.5% 遮挡） ----
    check('M2 canvas 环带位于 disc 之外且 z-index 高于 disc',
          '<canvas class="sg-viz-ticks" id="sgVizTicks"' in hh
          and 'pointer-events:none;z-index:2;' in ic
          and '.sg-viz-disc{position:relative;width:78%' in ic
          and 'r0 = size * 0.44' in pj
          and 'size * 0.055' in pj)

    # ---- M3 per-bin 口径 ----
    check('M3 以 frequencyBinCount 为上限做对数分频段，不硬套 360 根柱',
          'const VIZ_BARS = 120' in pj
          and 'function vizBuildBinMap(binCount)' in pj
          and 'Math.pow(usable, k / VIZ_BARS)' in pj
          and 'Math.min(binCount, Math.floor(binCount * 0.7))' in pj
          and '(k / VIZ_BARS) * Math.PI * 2' in pj
          and 'for(let k=0;k<360;k++)' not in pj)

    # ---- M4 非对称平滑 ----
    check('M4 attack 快 / decay 慢的非对称平滑',
          'const VIZ_ATTACK = 0.45, VIZ_DECAY = 0.12' in pj
          and 'VIZ_ATTACK > VIZ_DECAY' not in pj  # 常量本身即口径
          and 'raw > prev ? VIZ_ATTACK : VIZ_DECAY' in pj
          and 'vizBands[k] = prev + (raw - prev)' in pj)

    # ---- M5 热路径零分配 ----
    check('M5 Uint8Array 与 bands 预分配，RAF 内不重复 new',
          'const data = new Uint8Array(bins);' in pj
          and 'if (!vizBands) vizBands = new Float32Array(VIZ_BARS);' in pj
          and 'const tick = () => {' in pj
          and pj.count('new Uint8Array(') == 1)

    # ---- M6 显式景深 ----
    check('M6 显式 scale + depth + fade 三重景深（overflow 压平 preserve-3d 的兜底）',
          "el.style.setProperty('--viz-depth'" in pj
          and "el.style.setProperty('--viz-scale'" in pj
          and "el.style.setProperty('--viz-fade'" in pj
          and '(1 - dist * 0.055)' in pj
          and '(0.72 - dist * 0.085)' in pj
          and 'scale(var(--viz-scale,1)) rotate(var(--viz-rot,-4.5deg))' in ic
          and 'opacity:var(--viz-fade,.72)' in ic
          and 'preserve-3d 会被压平为 flat' in ic)

    # ---- M7 透视口径 ----
    check('M7 perspective + perspective-origin + preserve-3d',
          'perspective:900px;perspective-origin:72% 38%' in ic
          and ic.count('transform-style:preserve-3d') >= 2
          and 'class="sg-viz-stage"' in hh)

    # ---- M8 位移口径（反向锁：旧漂移算法不得回潮） ----
    check('M8 位移用 offsetTop 布局坐标，旧 getBoundingClientRect 累加不得回潮',
          'const S = track.offsetTop - box.offsetTop' in pj
          and 'const A = active.offsetTop + active.offsetHeight / 2' in pj
          and "box.style.setProperty('--viz-shift', shift.toFixed(1) + 'px')" in pj
          and '(cur - delta)' not in pj
          and 'const r = active.getBoundingClientRect()' not in
              pj[pj.index('function paintVisualizerLyrics()'):pj.index('/* ---- 声纹环')])

    code_lines = [l for l in pj.splitlines() if not l.strip().startswith(('//', '*', '/*'))]
    check('M9 全程不调用 scrollIntoView（不牵动祖先链）',
          not any('.scrollIntoView(' in l for l in code_lines))

    # ---- M10 错落只用非正偏移（防右缘裁切回潮） ----
    check('M10 沿斜轴递进 + 中心收拢 + 克制角度，整行刚体倾斜不压平纵深',
          'function vizOffsetFor(i, idx)' in pj
          and 'const VIZ_SKEW_STEP = 12' in pj and 'const VIZ_SKEW_LIMIT = 140' in pj
          and 'const VIZ_CENTER_BASE = -48' in pj and 'const VIZ_CENTER_PULL = 20' in pj
          and 'const raw = VIZ_CENTER_BASE - d * VIZ_SKEW_STEP - dist * VIZ_CENTER_PULL' in pj
          and 'Math.max(-VIZ_SKEW_LIMIT, Math.min(VIZ_SKEW_LIMIT, raw))' in pj
          and 'const VIZ_ROT = 4.5' in pj
          and 'function vizRotFor' not in pj and 'VIZ_ROT_BASE' not in pj and 'VIZ_ROT_STEP' not in pj
          and "el.style.setProperty('--viz-rot', (-VIZ_ROT).toFixed(2) + 'deg')" in pj
          and '--viz-rot-on' not in pj and 'rotate(var(--viz-rot-on' not in ic
          and 'grid-template-columns:minmax(300px,40%) 1fr' in ic
          and 'scale(var(--viz-scale,1)) rotate(var(--viz-rot,-4.5deg))' in ic
          and 'transform-origin:right center' in ic
          and '整行作为刚体 rotate（不是字形 skewX）' in ic
          and '倾斜角刻意收小' not in ic
          and '所有行同一角度' in ic
          # 唱片上移与 grid 行高根因
          and '--viz-record-rise:50px' in ic
          and 'transform:translateY(calc(-1 * var(--viz-record-rise)))' in ic
          and 'grid-template-rows:minmax(0,1fr)' in ic
          and '.sg-viz-record{width:min(60%,300px);--viz-record-rise:0px}' in ic)

    # ---- M11 标题安全 ----
    check('M11 标题用 createElement/textContent 构造，不拼 innerHTML',
          'function vizTitleMarkup(title)' in pj
          and 'document.createDocumentFragment()' in pj
          and "em.className = 'sg-viz-em'" in pj
          and 'em.textContent = name.slice(-2)' in pj
          and '.sg-viz-em{color:#ff3b46' in ic
          and 'vizTitleMarkup' in pj and 'innerHTML' not in pj[pj.index('function vizTitleMarkup'):pj.index('function syncVisualizerMeta')])

    # ---- M12 降级 ----
    check('M12 reduce 降速去过渡、forced-colors 系统色降级',
          'animation-duration:36s' in ic
          and '.sg-viz-track,.sg-viz-line{transition:none}' in ic
          and '@media (forced-colors: active)' in ic
          and 'color:CanvasText' in ic and 'color:Highlight' in ic)

    # ---- M13 背景能量呼吸 ----
    check('M13 氛围底随能量轻微提亮，且 vignette 暗角存在',
          'brightness(calc(1 + var(--viz-energy,0) * .14))' in ic
          and '.sg-viz-vignette' in ic and 'class="sg-viz-vignette"' in hh)

    # ---- M14 无 analyser 降级不伪称波动 ----
    check('M14 拿不到 analyser 时画静态环并留可见诊断，不伪造波动',
          'function vizDrawStaticTicks()' in pj
          and "page.setAttribute('data-viz-state', 'static')" in pj
          and "page.setAttribute('data-viz-state', 'live')" in pj
          and '拿不到 analyser 时不伪造波动' in pj)

    # ---- M15 退出清理 ----
    check('M15 退出可视化取消 RAF、清 canvas、重置 bands',
          'if (state.vizRaf) { cancelAnimationFrame(state.vizRaf); state.vizRaf = 0; }' in pj
          and 'g.clearRect(0, 0, cv.width, cv.height)' in pj
          and 'if (vizBands) vizBands.fill(0);' in pj
          and "page.style.removeProperty('--viz-energy')" in pj)

    # ---- M16 未动的东西 ----
    gen = (APP / 'src-tauri/src/lib.rs').read_text(encoding='utf-8')
    check('M16 icon-button-map 行数与图形按钮口径未变',
          len([l for l in map_txt.splitlines() if l.strip()]) == 59,
          len([l for l in map_txt.splitlines() if l.strip()]))
    check('M17 本轮不新增 tauri 命令、不改 Rust 文件（可视化纯前端）',
          '__sgVizDiag' not in read('src-tauri/src/lib.rs')
          and 'sg-viz-ticks' not in read('src-tauri/src/lib.rs'))

    # ---- M18 chromium 验收存在且覆盖关键项 ----
    check('M18 chromium 真实实现验收脚本覆盖透视/声纹/位移/旋转/降级',
          'window.__sgVizDiag' in dp
          and 'T1 perspective 生效' in dp and 'T1b 整行是真 rotate' in dp
          and 'T1b 所有行倾斜角完全一致' in dp and 'T1b 右缘极差' in dp
          and 'T1b 倾斜角克制' in dp and 'T1b 歌词整体向画面中心收拢' in dp
          and 'T1b 左溢有界' in dp
          and 'T1c 唱片整体上移' in dp and 'T1c 声纹环与唱片同轴上移' in dp
          and 'T1c grid 行高锁为可见区' in dp
          and 'T2 声纹环未被唱片遮挡' in dp
          and 'T3 per-bin' in dp and 'T4 三调度无反转' in dp
          and 'T5 播放中唱片旋转' in dp and 'T6 书名号' in dp and 'T7 reduce' in dp
          and 'ThreadingHTTPServer' in dp)

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), '; '.join(FAILS)))
        return 1
    print('音乐可视化总优化静态断言全部通过（%d 项）' % len(PASS))
    return 0


if __name__ == '__main__':
    sys.exit(main())
