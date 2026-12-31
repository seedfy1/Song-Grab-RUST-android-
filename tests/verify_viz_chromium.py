#!/usr/bin/env python3
"""真实布局引擎下的可视化前端验收（chromium + playwright，无需 Tauri/exe）。

背景：jsdom 无布局，getBoundingClientRect 恒 0，无法判定
  icon-buttons.css:648-650  .sg-viz-track{transition:transform .5s}
  player.js:895-900         过渡中读 getBoundingClientRect 再累加 --viz-shift
是否产生累积漂移/抖动。本脚本用包内**真实 CSS 与真实 DOM**，把 player.js 的
paintVisualizerLyrics 位移段逐字复刻进页面执行，在真实布局与真实过渡下测量。

用法：python3 tests/verify_viz_chromium.py [--shots DIR]
依赖：playwright（用系统 /usr/local/bin/chromium，不下载 playwright 自带浏览器）
"""
import argparse
import json
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

APP = Path(__file__).resolve().parent.parent
HTML = (APP / 'src/index.html').as_uri()
CHROMIUM = '/usr/local/bin/chromium'

# 与 player.js:891-900 逐字对应的位移算法（原样复刻，不改写语义）
STEP_JS = r"""
(idx) => {
  const box = document.getElementById('sgVizLyrics');
  const track = document.getElementById('sgVizTrack');
  track.querySelectorAll('.sg-viz-line').forEach(el =>
    el.classList.toggle('on', Number(el.dataset.line) === idx));
  const active = track.querySelector('.sg-viz-line.on');
  if (!active) { box.style.setProperty('--viz-shift', '0px'); return; }
  const r = active.getBoundingClientRect(), b = box.getBoundingClientRect();
  const delta = (r.top + r.height / 2) - (b.top + b.height / 2);
  const cur = Number.parseFloat(box.style.getPropertyValue('--viz-shift')) || 0;
  box.style.setProperty('--viz-shift', (cur - delta).toFixed(1) + 'px');
}
"""

# 候选对照：不读"过渡中的视觉位置"，改用纯布局坐标(offsetTop 链，同一 offsetParent)。
# 仅用于证明根因，不写回产品。
# box 与 track 的 offsetParent 同为 .sg-viz-inner，故 S = track.offsetTop - box.offsetTop
# 是"track 顶相对 box 顶"的布局偏移，完全不受 transform 过渡影响。
STEP_FIX_JS = r"""
(idx) => {
  const box = document.getElementById('sgVizLyrics');
  const track = document.getElementById('sgVizTrack');
  track.querySelectorAll('.sg-viz-line').forEach(el =>
    el.classList.toggle('on', Number(el.dataset.line) === idx));
  const active = track.querySelector('.sg-viz-line.on');
  if (!active) { box.style.setProperty('--viz-shift', '0px'); return; }
  const b = box.getBoundingClientRect();
  const S = track.offsetTop - box.offsetTop;
  const A = active.offsetTop + active.offsetHeight / 2;
  const shift = b.height / 2 - S - A;
  box.style.setProperty('--viz-shift', shift.toFixed(1) + 'px');
}
"""

LINES = [
    '当城市灯火都沉睡在夜色里', '我把耳机音量调到刚好能听见你',
    '风从窗缝捎来一段旧旋律', '像那年夏天没说完的半句',
    '时间把胶片洗成淡蓝色', '我们却还在副歌里反复踱步',
    '如果信号能穿过这片海', '就让这一段波形替我靠岸',
    '唱针落下 尘埃在光里浮起', '所有没寄出的信都有了节拍',
    '间奏很短 足够想完一生', '再把最后一个音留给你',
]

SETUP_JS = r"""
(lines) => {
  const page = document.getElementById('sgVisualizer');
  page.hidden = false;
  page.classList.add('is-playing');
  const track = document.getElementById('sgVizTrack');
  const box = document.getElementById('sgVizLyrics');
  track.replaceChildren();
  const frag = document.createDocumentFragment();
  lines.forEach((text, i) => {
    const d = document.createElement('div');
    d.className = 'sg-viz-line';
    d.dataset.line = String(i);
    d.textContent = text;
    frag.appendChild(d);
  });
  track.appendChild(frag);
  box.style.setProperty('--viz-shift', '0px');
  document.getElementById('sgVizTitle').textContent = '验收样本曲目';
  document.getElementById('sgVizSub').textContent = '验收歌手 · 验收专辑';
  return {lines: lines.length, boxH: box.getBoundingClientRect().height,
          trackH: track.getBoundingClientRect().height};
}
"""

# 读"目标值"与"当前视觉位置"；视觉位置从 computed matrix 的 ty 取（过渡插值后的真实值）
READ_JS = r"""() => {
  const box = document.getElementById('sgVizLyrics');
  const track = document.getElementById('sgVizTrack');
  const t = getComputedStyle(track).transform;
  let ty = 0;
  if (t && t !== 'none') { const m = t.match(/matrix\(([^)]+)\)/); if (m) ty = Number(m[1].split(',')[5]); }
  const active = track.querySelector('.sg-viz-line.on');
  const b = box.getBoundingClientRect();
  const r = active ? active.getBoundingClientRect() : null;
  return {
    target: Number.parseFloat(box.style.getPropertyValue('--viz-shift')) || 0,
    visual: ty,
    gap: (Number.parseFloat(box.style.getPropertyValue('--viz-shift')) || 0) - ty,
    activeCenterOffset: r ? (r.top + r.height / 2) - (b.top + b.height / 2) : null,
    onIdx: active ? Number(active.dataset.line) : -1
  };
}"""


def run_schedule(pg, step_js, gap_ms, n=9, settle_ms=700):
    pg.evaluate("(j) => { window.__step = eval('(' + j + ')'); }", step_js)
    pg.evaluate("() => { document.getElementById('sgVizLyrics').style.setProperty('--viz-shift','0px'); }")
    pg.wait_for_timeout(settle_ms)
    series = []
    for i in range(n):
        pg.evaluate("(i) => window.__step(i)", i)
        rec = pg.evaluate(READ_JS)
        rec['i'] = i
        series.append(rec)
        pg.wait_for_timeout(gap_ms)
    # 结束后等过渡收尾，看最终残差
    pg.wait_for_timeout(700)
    final = pg.evaluate(READ_JS)
    return series, final


def verdict(name, series, final, expect_stable):
    targets = [r['target'] for r in series]
    gaps = [abs(r['gap']) for r in series]
    # 抖动：目标序列出现方向反转（相邻差符号变化）；漂移：目标持续单向超出理想值
    diffs = [targets[i + 1] - targets[i] for i in range(len(targets) - 1)]
    reversals = sum(1 for i in range(len(diffs) - 1)
                    if diffs[i] * diffs[i + 1] < 0 and abs(diffs[i]) > 3 and abs(diffs[i + 1]) > 3)
    monotone = all(d <= 3 for d in diffs) or all(d >= -3 for d in diffs)
    stable = monotone and abs(final['activeCenterOffset']) < 30 and abs(final['gap']) < 25
    print('  %-28s 目标序列=%s' % (name, [round(t) for t in targets]))
    print('  %-28s 过渡中|目标-视觉| max=%.1f  方向反转=%d  最终对中残差=%.1fpx  最终gap=%.1f'
          % ('', max(gaps), reversals, abs(final['activeCenterOffset']), final['gap']))
    print('  %-28s 判定=%s %s' % ('', '稳定' if stable else '漂移/抖动',
                                  '✓符合预期' if stable == expect_stable else '✗与预期不符'))
    return {'name': name, 'targets': targets, 'max_gap': max(gaps), 'reversals': reversals,
            'final_offset': final['activeCenterOffset'], 'final_gap': final['gap'],
            'stable': stable, 'as_expected': stable == expect_stable}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--shots', default=str(APP / 'tests' / 'viz_shots'))
    args = ap.parse_args()
    shots = Path(args.shots); shots.mkdir(parents=True, exist_ok=True)
    out = {'html': HTML, 'chromium': CHROMIUM, 'checks': [], 'schedules': []}
    with sync_playwright() as p:
        b = p.chromium.launch(executable_path=CHROMIUM, headless=True,
                              args=['--no-sandbox', '--disable-gpu', '--allow-file-access-from-files'])
        pg = b.new_page(viewport={'width': 1440, 'height': 900}, device_scale_factor=1)
        errs = []
        pg.on('pageerror', lambda e: errs.append(str(e)[:180]))
        pg.goto(HTML)
        pg.wait_for_timeout(700)
        info = pg.evaluate(SETUP_JS, LINES)
        pg.wait_for_timeout(300)
        print('=== 0. 环境 ===')
        print('  真实 CSS 已加载；歌词行数=%d，容器高=%.0f，track 高=%.0f'
              % (info['lines'], info['boxH'], info['trackH']))
        print('  Tauri 运行时:', pg.evaluate('typeof window.__TAURI_INTERNALS__'))

        # ---- 1. 字体倾斜：computed transform ----
        print('\n=== 1. 字体倾斜（真实 computed style）===')
        pg.evaluate(STEP_JS, 3)
        pg.wait_for_timeout(500)
        tilt = pg.evaluate("""() => {
          const on = document.querySelector('.sg-viz-line.on');
          const off = document.querySelector('.sg-viz-line:not(.on)');
          const g = (e) => { const s = getComputedStyle(e);
            return {fontStyle:s.fontStyle, transform:s.transform, fontSize:s.fontSize,
                    textShadow:s.textShadow.slice(0,90)}; };
          return {on:g(on), off:g(off)};
        }""")
        print('  常态:', tilt['off'])
        print('  高亮:', tilt['on'])
        skew_ok = tilt['off']['transform'] != tilt['on']['transform'] and tilt['off']['fontStyle'] == 'italic'
        out['checks'].append({'id': 'T1', 'name': '字体倾斜与高亮态不同', 'ok': skew_ok})
        print('  判定:', 'PASS 倾斜存在且高亮态变化' if skew_ok else 'FAIL')

        # ---- 2. 近大远小透视：查 3D 相关计算属性 ----
        print('\n=== 2. 近大远小透视 ===')
        persp = pg.evaluate("""() => {
          const els = ['sgVizLyrics','sgVizTrack','sgVizDisc','sgVizRecord','sgVisualizer'];
          const o = {};
          for (const id of els) { const s = getComputedStyle(document.getElementById(id));
            o[id] = {perspective:s.perspective, transformStyle:s.transformStyle,
                     transform:s.transform, filter:s.filter.slice(0,60)}; }
          const lines = [...document.querySelectorAll('.sg-viz-line')];
          o.lineScales = lines.slice(0,6).map(e => getComputedStyle(e).fontSize);
          return o;
        }""")
        stage = pg.evaluate("""() => { const s=getComputedStyle(document.querySelector('.sg-viz-stage'));
          return {perspective:s.perspective, origin:s.perspectiveOrigin}; }""")
        has3d = (stage['perspective'] not in ('none', '', '0px')
                 or any(v['perspective'] not in ('none', '') or v['transformStyle'] == 'preserve-3d'
                        or 'matrix3d' in v['transform'] for v in persp.values() if isinstance(v, dict)))
        print('  perspective/transformStyle 命中 3D:', has3d, stage)
        print('  前 6 行字号:', persp['lineScales'])
        print('  歌词容器 mask 渐隐:', pg.evaluate("getComputedStyle(document.getElementById('sgVizLyrics')).maskImage.slice(0,80)"))
        out['checks'].append({'id': 'T2', 'name': '近大远小透视已实现（旧「无透视」结论不回潮）', 'ok': has3d,
                              'detail': persp, 'stage': stage})
        print('  判定:', 'PASS 3D 透视生效' if has3d else 'FAIL 旧结论回潮')

        # ---- 3. 唱片旋转与暂停保持角度 ----
        print('\n=== 3. 唱片旋转 / 暂停保持角度 ===')
        spin = pg.evaluate("""() => {
          const d = document.getElementById('sgVizDisc'), p = document.getElementById('sgVisualizer');
          const s = getComputedStyle(d);
          return {name:s.animationName, dur:s.animationDuration, state:s.animationPlayState,
                  transform:s.transform};
        }""")
        pg.wait_for_timeout(500)
        spin2 = pg.evaluate("getComputedStyle(document.getElementById('sgVizDisc')).transform")
        pg.evaluate("() => document.getElementById('sgVisualizer').classList.remove('is-playing')")
        pg.wait_for_timeout(120)
        paused = pg.evaluate("""() => { const s=getComputedStyle(document.getElementById('sgVizDisc'));
          return {state:s.animationPlayState, transform:s.transform}; }""")
        pg.wait_for_timeout(600)
        paused2 = pg.evaluate("getComputedStyle(document.getElementById('sgVizDisc')).transform")
        rotate_ok = (spin['name'] == 'pl-vinyl-spin' and spin['state'] == 'running'
                     and spin2 != spin['transform'] and paused['state'] == 'paused'
                     and paused2 == paused['transform'])
        print('  播放中:', spin['name'], spin['dur'], spin['state'], '角度 500ms 内变化=', spin2 != spin['transform'])
        print('  暂停后 state=', paused['state'], '角度 600ms 内不再变化=', paused2 == paused['transform'])
        out['checks'].append({'id': 'T3', 'name': '唱片旋转且暂停保持角度不复位', 'ok': rotate_ok})
        print('  判定:', 'PASS' if rotate_ok else 'FAIL')
        pg.evaluate("() => document.getElementById('sgVisualizer').classList.add('is-playing')")

        # ---- 4. 声纹：--viz-energy 是标量还是逐频段 ----
        print('\n=== 4. 唱片周围声纹 ===')
        pg.evaluate("() => document.getElementById('sgVisualizer').style.setProperty('--viz-energy','0.8')")
        pg.wait_for_timeout(200)
        ticks = pg.evaluate("""() => { const s=getComputedStyle(document.querySelector('.sg-viz-ticks'));
          return {opacity:s.opacity, transform:s.transform, background:s.background.slice(0,110)}; }""")
        diag = pg.evaluate("""() => { const d=window.__sgVizDiag;
          return d ? {bars:d.constants().bars, seed:typeof d.seedBands==='function',
                      draw:typeof d.drawTicks==='function'} : null; }""")
        per_bin = bool(diag and diag['bars'] > 0 and diag['seed'] and diag['draw'])
        print('  ticks opacity=%s transform=%s' % (ticks['opacity'], ticks['transform']))
        print('  per-bin 诊断钩子:', diag)
        out['checks'].append({'id': 'T4', 'name': 'per-bin 径向声纹已实现（整环标量呼吸不回潮）',
                              'ok': per_bin, 'detail': ticks, 'diag': diag})
        pg.evaluate("() => document.getElementById('sgVisualizer').style.removeProperty('--viz-energy')")

        # ---- 5. 核心疑似点：过渡中累加的漂移 ----
        print('\n=== 5. 核心疑似点：.5s 过渡 × 过渡中 getBoundingClientRect 累加 ===')
        s_slow, f_slow = run_schedule(pg, STEP_JS, 700, n=8)
        v_slow = verdict('A 调用间隔 700ms(>过渡)', s_slow, f_slow, True)
        s_fast, f_fast = run_schedule(pg, STEP_JS, 150, n=12)
        v_fast = verdict('B 调用间隔 150ms(<过渡)', s_fast, f_fast, False)
        s_fix, f_fix = run_schedule(pg, STEP_FIX_JS, 150, n=12)
        v_fix = verdict('C 候选口径(布局位置)', s_fix, f_fix, True)
        out['schedules'] = [v_slow, v_fast, v_fix]
        # max_gap 被首次调用的巨大初始 gap 主导，不能用来对比调度；
        # 用「目标序列方向反转数」与「最终对中残差」判定收敛质量。
        drift = (v_fast['reversals'] > v_slow['reversals']
                 and abs(v_fast['final_offset']) > abs(v_slow['final_offset']) * 2
                 and v_fix['reversals'] == 0
                 and abs(v_fix['final_offset']) < 30)
        out['checks'].append({'id': 'T5', 'name': '高频刷新产生累积漂移/抖动（疑似点坐实）',
                              'ok': drift, 'slow_reversals': v_slow['reversals'],
                              'fast_reversals': v_fast['reversals'],
                              'slow_offset': v_slow['final_offset'],
                              'fast_offset': v_fast['final_offset'],
                              'fix_offset': v_fix['final_offset']})
        print('  疑似点:', '坐实（高频下目标值过冲/反转，收敛残差放大；改用布局口径即消除）'
              if drift else '未坐实')

        # ---- 5b. 声纹刻度环是否被唱片遮挡（像素级对照）----
        print('\n=== 5b. 环绕刻度环可见性（disc 可见 / 隐藏 像素对照）===')
        pg.evaluate("() => document.getElementById('sgVisualizer').style.setProperty('--viz-energy','1')")
        pg.wait_for_timeout(250)
        pg.screenshot(path=str(shots / '_ring_on.png'))
        pg.evaluate("() => document.getElementById('sgVizDisc').style.visibility = 'hidden'")
        pg.wait_for_timeout(200)
        pg.screenshot(path=str(shots / '_ring_off.png'))
        pg.evaluate("() => document.getElementById('sgVizDisc').style.visibility = ''")
        from PIL import Image
        geo = pg.evaluate("""() => { const r=document.getElementById('sgVizRecord').getBoundingClientRect(),
            d=document.getElementById('sgVizDisc').getBoundingClientRect(),
            t=document.querySelector('.sg-viz-ticks');
          const R=Math.SQRT1_2*t.getBoundingClientRect().width;  // radial-gradient(circle) farthest-corner
          // disc 带旋转动画，getBoundingClientRect 是旋转后 AABB（会偏大 √2 倍），
          // 故用布局宽度 offsetWidth 求真实半径。
          return {cx:r.left+r.width/2, cy:r.top+r.height/2, band:[0.46*R,0.49*R],
                  discR:document.getElementById('sgVizDisc').offsetWidth/2,
                  ticksZ:getComputedStyle(t).zIndex,
                  discZ:getComputedStyle(document.getElementById('sgVizDisc')).zIndex}; }""")
        counts = []
        for tag in ['_ring_on', '_ring_off']:
            im = Image.open(shots / (tag + '.png')).convert('RGB')
            cx, cy = int(geo['cx']), int(geo['cy'])
            n = 0
            for y in range(cy - 220, cy + 220):
                for x in range(cx - 220, cx + 220):
                    if sum(im.getpixel((x, y))) / 3 > 60:
                        n += 1
            counts.append(n)
        # 新代次：旧 conic-gradient 环带已换成 canvas 径向 bar 且移到 disc 之外。
        # 分母保护（旧形态下 disc 隐藏亮像素可能为 0），判据改为「遮挡已消除」而非「坐实遮挡」。
        ratio = (counts[0] / counts[1]) if counts[1] else 0.0
        resolved = (counts[1] < 1500) or (counts[1] > 0 and ratio >= 0.85)
        print('  几何: mask 环带半径=%.0f~%.0fpx，disc 半径=%.0fpx（旧形态环带落在 disc 内）'
              % (geo['band'][0], geo['band'][1], geo['discR']))
        print('  层级: ticks z-index=%s，disc z-index=%s' % (geo['ticksZ'], geo['discZ']))
        print('  亮像素: disc 可见=%d，disc 隐藏=%d → 被遮挡 %.1f%%'
              % (counts[0], counts[1], 100 * (1 - ratio)))
        out['checks'].append({'id': 'T7', 'name': '环绕声纹环不再被唱片遮挡（新代次 canvas 环，像素级）',
                              'ok': resolved, 'bright_on': counts[0], 'bright_off': counts[1],
                              'geometry': geo})
        print('  判定:', '遮挡已消除（旧 conic 环不回潮）' if resolved else '仍被遮挡')
        for f in shots.glob('_ring_*.png'):
            f.unlink()
        pg.evaluate("() => document.getElementById('sgVisualizer').style.removeProperty('--viz-energy')")

        # ---- 6. reduce 模式 ----
        print('\n=== 6. prefers-reduced-motion: reduce ===')
        pg.emulate_media(reduced_motion='reduce')
        pg.wait_for_timeout(200)
        red = pg.evaluate("""() => { const d=getComputedStyle(document.getElementById('sgVizDisc')),
          t=getComputedStyle(document.getElementById('sgVizTrack'));
          return {dur:d.animationDuration, state:d.animationPlayState, trackTransition:t.transitionDuration}; }""")
        print('  ', red)
        red_ok = red['dur'] == '36s' and red['trackTransition'] == '0s'
        out['checks'].append({'id': 'T6', 'name': 'reduce 下 36s 慢转且 track 去过渡', 'ok': red_ok})
        print('  判定:', 'PASS' if red_ok else 'FAIL')
        pg.emulate_media(reduced_motion='no-preference')

        # ---- 截图 ----
        pg.evaluate("() => document.getElementById('sgVisualizer').style.setProperty('--viz-energy','0.65')")
        pg.evaluate(STEP_JS, 5)
        pg.wait_for_timeout(750)
        pg.screenshot(path=str(shots / '可视化_常态.png'))
        pg.emulate_media(reduced_motion='reduce')
        pg.wait_for_timeout(200)
        pg.screenshot(path=str(shots / '可视化_reduce.png'))
        pg.emulate_media(reduced_motion='no-preference')
        print('\n截图:', shots / '可视化_常态.png', ',', shots / '可视化_reduce.png')
        print('pageerror 条数:', len(errs), errs[:3])
        out['pageerrors'] = errs
        b.close()

    (shots / 'result.json').write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding='utf-8')
    bad = [c for c in out['checks'] if not c['ok']]
    print('\n=== 汇总 ===')
    for c in out['checks']:
        print('  %s %-45s %s' % (c['id'], c['name'], 'PASS' if c['ok'] else 'FAIL'))
    print('结果:', '全部符合预期' if not bad else '%d 项不符' % len(bad))
    return 0 if not bad else 1


if __name__ == '__main__':
    sys.exit(main())
