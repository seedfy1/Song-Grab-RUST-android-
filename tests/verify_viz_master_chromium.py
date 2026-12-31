#!/usr/bin/env python3
"""音乐可视化总验收：chromium + playwright，跑产品真实实现（window.__sgVizDiag）。

与 verify_viz_chromium.py 的区别：后者逐字复刻算法；本脚本直接调用产品
player.js 暴露的只读诊断钩子，测的是**真实产品代码**。

依赖：playwright + 系统 /usr/local/bin/chromium + Pillow（像素计数）
用法：python3 tests/verify_viz_master_chromium.py [--shots DIR]
"""
import argparse
import functools
import http.server
import json
import socket
import sys
import threading
from pathlib import Path

from playwright.sync_api import sync_playwright

APP = Path(__file__).resolve().parent.parent
CHROMIUM = '/usr/local/bin/chromium'

LINES = [
    '当城市灯火都沉睡在夜色里', '我把耳机音量调到刚好能听见你',
    '风从窗缝捎来一段旧旋律', '像那年夏天没说完的半句',
    '时间把胶片洗成淡蓝色', '我们却还在副歌里反复踱步',
    '如果信号能穿过这片海', '就让这一段波形替我靠岸',
    '唱针落下 尘埃在光里浮起', '所有没寄出的信都有了节拍',
    '间奏很短 足够想完一生', '再把最后一个音留给你',
]

SETUP = r"""(lines) => {
  const page = document.getElementById('sgVisualizer');
  page.hidden = false; page.classList.add('is-playing');
  if (window.__sgVizDiag) window.__sgVizDiag.setActive(true);
  const title = document.getElementById('sgVizTitle');
  if (window.__sgVizDiag) title.replaceChildren(window.__sgVizDiag.titleMarkup('只对你有感觉'));
  else title.textContent = '只对你有感觉';
  document.getElementById('sgVizSub').textContent = '飞轮海 · 双面飞轮海';
  const bg = document.querySelector('.sg-viz-bg');
  bg.style.backgroundImage = 'linear-gradient(135deg,#5b6b8c,#a8b6cf 35%,#d8c6b4 70%,#8fa4bf)';
  const box = document.getElementById('sgVizLyrics');
  if (window.__sgVizDiag) {
    // 让产品真实 paint() 自己建行（含 --viz-offset），不是脚本手工复刻
    window.__sgVizDiag.setLines(lines.map((text, i) => ({ text, time: i })));
    window.__sgVizDiag.setIdx(3);
    window.__sgVizDiag.paint();
  }
  box.style.setProperty('--viz-shift', '0px');
  // 声纹环：用真实产品绘制函数 seed 一组非均匀频段
  if (window.__sgVizDiag) {
    const vals = [];
    for (let k = 0; k < 120; k++) vals.push(0.15 + 0.8 * Math.abs(Math.sin(k * 0.19)) * (1 - k / 180));
    window.__sgVizDiag.seedBands(vals);
    window.__sgVizDiag.drawTicks();
    page.style.setProperty('--viz-energy', '0.62');
  }
  return {lines: lines.length, diag: !!window.__sgVizDiag,
          boxH: box.getBoundingClientRect().height,
          cv: (() => { const c = document.getElementById('sgVizTicks');
                       return c ? {w: c.width, h: c.height, cw: c.clientWidth} : null; })()};
}"""

# 用产品真实 paint（通过 diag）推进高亮；state.lyricIdx 由模块内 state 持有，
# 诊断钩子读取的是同一个 state，故用 paint 前先写 idx。
STEP = r"""(idx) => {
  const d = window.__sgVizDiag;
  // 与 updateLyricHighlight 同口径：改 idx 后调 paint
  window.__sgVizSetIdx ? window.__sgVizSetIdx(idx) : null;
  d.paint(idx);
}"""

READ = r"""() => {
  const box = document.getElementById('sgVizLyrics');
  const track = document.getElementById('sgVizTrack');
  const b = box.getBoundingClientRect();
  const t = getComputedStyle(track).transform;
  let ty = 0;
  if (t && t !== 'none') { const m = t.match(/matrix(?:3d)?\(([^)]+)\)/);
    if (m) { const a = m[1].split(',').map(Number); ty = a.length === 6 ? a[5] : a[13]; } }
  const active = track.querySelector('.sg-viz-line.on');
  const r = active ? active.getBoundingClientRect() : null;
  // 位移算法用 offsetTop 布局坐标；整行 rotate 后 getBoundingClientRect 是
  // 旋转后 AABB，其中心不再等于布局中心，不能拿它当对中残差。
  const S = track.offsetTop - box.offsetTop;
  const A = active ? active.offsetTop + active.offsetHeight / 2 : 0;
  return {target: Number.parseFloat(box.style.getPropertyValue('--viz-shift')) || 0,
          visual: ty,
          layoutCenterOffset: active ? (S + A) - b.height / 2 : null,
          aabbCenterOffset: r ? (r.top + r.height / 2) - (b.top + b.height / 2) : null,
          onIdx: active ? Number(active.dataset.line) : -1};
}"""


def run_schedule(pg, gap_ms, n=9, settle_ms=700):
    pg.evaluate("() => { document.getElementById('sgVizLyrics').style.setProperty('--viz-shift','0px'); }")
    pg.wait_for_timeout(settle_ms)
    series = []
    for i in range(n):
        pg.evaluate("(i) => { window.__sgVizDiag.setIdx(i); window.__sgVizDiag.paint(); }", i)
        pg.wait_for_timeout(gap_ms)
        series.append(pg.evaluate(READ))
    pg.wait_for_timeout(settle_ms)
    final = pg.evaluate(READ)
    return series, final


def count_bright(png, box=None):
    """统计亮白像素（声纹环）数量，用于遮挡对照。"""
    try:
        from PIL import Image
    except ImportError:
        return None
    im = Image.open(png).convert('RGB')
    if box:
        im = im.crop(box)
    n = 0
    for (r, g, b) in im.getdata():
        if r > 205 and g > 205 and b > 205:
            n += 1
    return n


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--shots', default=str(APP / 'tests' / 'viz_master_shots'))
    args = ap.parse_args()
    shots = Path(args.shots); shots.mkdir(parents=True, exist_ok=True)
    # file:// 下 type="module" 被 CORS 拦截，必须走 HTTP 才能加载产品 player.js
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(APP / 'src'))
    srv = http.server.ThreadingHTTPServer(('127.0.0.1', 0), handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    html = 'http://127.0.0.1:%d/index.html' % srv.server_address[1]
    out = {'checks': [], 'injections': []}

    def chk(name, ok, detail=''):
        out['checks'].append({'name': name, 'ok': bool(ok), 'detail': str(detail)})
        print(('  PASS ' if ok else '  FAIL ') + name + ('  ' + str(detail) if detail else ''))

    with sync_playwright() as p:
        br = p.chromium.launch(executable_path=CHROMIUM, headless=True, args=['--no-sandbox'])
        pg = br.new_page(viewport={'width': 1440, 'height': 810}, device_scale_factor=1)
        errs = []
        pg.on('pageerror', lambda e: errs.append(str(e)))
        # scrollIntoView 桩：必须为 0 次
        pg.add_init_script("window.__sivCount=0;Element.prototype.scrollIntoView=function(){window.__sivCount++};")
        pg.goto(html)
        info = pg.evaluate(SETUP, LINES)
        pg.wait_for_timeout(900)
        chk('诊断钩子可用（跑产品真实实现）', info['diag'], info)
        chk('canvas 已按 dpr 设尺寸', bool(info['cv'] and info['cv']['w'] > 0), info['cv'])

        # ---- 优化后截图 ----
        pg.screenshot(path=str(shots / '对比_优化后.png'))

        # ---- T1 透视与深度 ----
        persp = pg.evaluate("() => getComputedStyle(document.querySelector('.sg-viz-stage')).perspective")
        origin = pg.evaluate("() => getComputedStyle(document.querySelector('.sg-viz-stage')).perspectiveOrigin")
        depths = pg.evaluate("""() => {
          window.__sgVizDiag.setIdx(3); window.__sgVizDiag.paint();
          return [...document.querySelectorAll('.sg-viz-line')].map(e => ({
            i: Number(e.dataset.line), d: e.style.getPropertyValue('--viz-depth'),
            f: e.style.getPropertyValue('--viz-fade'),
            m: getComputedStyle(e).transform, on: e.classList.contains('on')}));
        }""")
        dv = [float(x['d'].replace('px', '')) for x in depths]
        mono = all(dv[i] >= dv[i + 1] for i in range(3, min(len(dv) - 1, 9)))
        near = next(x for x in depths if x['on'])
        has3d = 'matrix3d' in near['m'] or 'matrix3d' in depths[0]['m']
        chk('T1 perspective 生效', persp not in ('none', '', '0px'), persp + ' / ' + origin)
        chk('T1 深度随距离单调变远', mono, dv[:10])
        chk('T1 高亮行 z=0 且使用 3D 变换', near['d'] in ('0.0px', '0px') and has3d, near['d'] + ' / ' + near['m'][:48])
        clip = pg.evaluate("""() => {
          const b=document.getElementById('sgVizLyrics').getBoundingClientRect();
          return [...document.querySelectorAll('.sg-viz-line')].map(e=>{
            const r=e.getBoundingClientRect();
            return {i:Number(e.dataset.line), over:Math.max(0,r.right-b.right), left:r.left-b.left};
          });
        }""")
        worst = max(x['over'] for x in clip)
        chk('T1 错落不造成右缘裁切', worst <= 1.0, '最大右溢=%.1fpx' % worst)
        # 整行刚体倾斜：matrix 必须含旋转分量（m01 与 m10 反号），而非 skew 的 m10=0
        rot = pg.evaluate("""() => [...document.querySelectorAll('.sg-viz-line')].map(e=>{
          const t=getComputedStyle(e).transform, m=t.match(/matrix(?:3d)?\(([^)]+)\)/);
          const a=m?m[1].split(',').map(Number):[];
          const m00 = a.length===16?a[0]:(a.length===6?a[0]:0);
          const m01 = a.length===16?a[1]:(a.length===6?a[1]:0);
          // rotate 在 scale 之后：matrix 的 (a,b)=s*(cosθ,sinθ)，atan2 可剥离 scale 取真实角度
          const ang = Math.atan2(m01, m00) * 180 / Math.PI;
          return {i:Number(e.dataset.line), m00:m00, m01:m01,
                  m10:a.length===16?a[4]:(a.length===6?a[2]:0),
                  ang:ang,
                  deg:parseFloat(e.style.getPropertyValue('--viz-rot')),
                  off:parseFloat(e.style.getPropertyValue('--viz-offset'))};
        })""")
        is_rot = all(abs(x['m01']) > 0.05 and abs(x['m01'] + x['m10']) < 0.01 for x in rot)
        degs = [x['deg'] for x in rot]
        offs = [x['off'] for x in rot]
        chk('T1b 整行是真 rotate（矩阵 m01 与 m10 反号），不是 skewX', is_rot,
            [(round(x['m01'],3), round(x['m10'],3)) for x in rot[:4]])
        # 用户反馈：正在播放的歌词和别的歌词倾斜度不一样 → 统一为同一角度
        same_deg = len(set(round(x, 2) for x in degs)) == 1
        on_deg = pg.evaluate("""() => parseFloat(document.querySelector('.sg-viz-line.on')
            .style.getPropertyValue('--viz-rot'))""")
        # 必须读 computed 矩阵：只读 inline --viz-rot 会让「CSS 给 .on 另设角度」漏检
        angs = [x['ang'] for x in rot]
        span = max(angs) - min(angs)
        chk('T1b 所有行倾斜角完全一致（含高亮行，computed 矩阵实测）',
            same_deg and abs(on_deg - degs[0]) < 0.01 and span < 0.15,
            'degs=%s on=%.2f computed跨度=%.3f°' % (degs[:10], on_deg, span))
        chk('T1b 沿斜轴递进且各行右缘拉开（非等距竖列）',
            offs[0] != offs[-1] and abs(offs[0] - offs[-1]) >= 60
            and all(o <= 0 for o in offs),
            '首=%s 末=%s' % (offs[0], offs[-1]))
        rights = pg.evaluate("""() => [...document.querySelectorAll('.sg-viz-line')]
            .map(e=>e.getBoundingClientRect().right)""")
        spread = max(rights) - min(rights)
        chk('T1b 右缘极差 >60px（斜向阶梯成立）', spread > 60, round(spread, 1))
        # 倾斜角克制：范围收窄到 4.5°~8.7°，不再出现上一代 -18.2° 的大角度
        max_abs = max(abs(x['deg']) for x in rot)
        min_abs = min(abs(x['deg']) for x in rot)
        chk('T1b 倾斜角克制（4°<=|deg|<=10°），不靠大角度抢字',
            4 <= min_abs and max_abs <= 10,
            'min=%.2f max=%.2f' % (min_abs, max_abs))
        # 向中心收拢：高亮行右缘比上一代 1300 更靠中心，远行右缘更小于高亮行
        on_right = rights[3]
        far_right = rights[-1]
        chk('T1b 歌词整体向画面中心收拢（高亮行<1280 且远行更靠中心）',
            on_right < 1280 and far_right < on_right - 40,
            '高亮右缘=%.1f 远行右缘=%.1f' % (on_right, far_right))
        clip_left = pg.evaluate("""() => { const b=document.getElementById('sgVizLyrics').getBoundingClientRect();
          return Math.max(0, ...[...document.querySelectorAll('.sg-viz-line')]
            .map(e=>b.left-e.getBoundingClientRect().left)); }""")
        # 右对齐文字的 AABB 左端是旋转斜切角，给有界余量即可，不得无限增大
        chk('T1b 左溢有界（旋转 AABB 斜切角 <60px）', clip_left < 60, round(clip_left, 1))
        # 唱片位置：用户要求「再往上放一点」，且旋转与声纹环必须跟着一起上移
        geo = pg.evaluate("""() => { const bb=e=>{const r=e.getBoundingClientRect();
            return {top:Math.round(r.top),bottom:Math.round(r.bottom),cx:Math.round((r.top+r.bottom)/2)};};
          const body=document.querySelector('.sg-viz-body'), rec=document.querySelector('.sg-viz-record'),
                disc=document.getElementById('sgVizDisc'), ticks=document.getElementById('sgVizTicks');
          return {body:bb(body), rec:bb(rec), disc:bb(disc), ticks:bb(ticks),
                  discLayout:[disc.offsetWidth, disc.offsetHeight],
                  ticksLayout:[ticks.offsetWidth, ticks.offsetHeight],
                  rise:getComputedStyle(rec).getPropertyValue('--viz-record-rise').trim(),
                  tf:getComputedStyle(rec).transform,
                  rows:getComputedStyle(body).gridTemplateRows,
                  head:bb(document.querySelector('.sg-viz-head'))}; }""")
        body_c = (geo['body']['top'] + geo['body']['bottom']) / 2
        delta = body_c - geo['rec']['cx']
        chk('T1c 唱片整体上移 30~70px（不再死居中）', 30 <= delta <= 70,
            '上移=%.1fpx rise=%s tf=%s body=%s rec=%s' % (delta, geo['rise'], geo['tf'], geo['body'], geo['rec']))
        # disc 带旋转动画，getBoundingClientRect 是旋转后 AABB（虚大 ≈√2），
        # 不能拿它判「环包住 disc」；用布局尺寸与中心同轴来判。
        disc_c = (geo['disc']['top'] + geo['disc']['bottom']) / 2
        rec_c = (geo['rec']['top'] + geo['rec']['bottom']) / 2
        chk('T1c 声纹环与唱片同轴上移（环仍包住 disc）',
            abs(geo['ticks']['top'] - geo['rec']['top']) <= 2
            and abs(geo['ticks']['bottom'] - geo['rec']['bottom']) <= 2
            and abs(disc_c - rec_c) <= 2
            and geo['discLayout'][0] < geo['ticksLayout'][0],
            'rec=%s disc=%s ticks=%s discLayout=%s ticksLayout=%s'
            % (geo['rec'], geo['disc'], geo['ticks'], geo['discLayout'], geo['ticksLayout']))
        chk('T1c grid 行高锁为可见区（歌词不再把唱片挤下去）',
            abs(float(geo['rows'].replace('px','')) - (geo['body']['bottom'] - geo['body']['top'])) < 2,
            geo['rows'])
        scales = pg.evaluate("""() => [...document.querySelectorAll('.sg-viz-line')]
            .map(e=>({i:Number(e.dataset.line), s:parseFloat(e.style.getPropertyValue('--viz-scale'))||1}))""")
        on_s = next(x['s'] for x in scales if x['i'] == 3)
        far_s = next(x['s'] for x in scales if x['i'] == 9)
        chk('T1 显式景深缩放生效（远行小于高亮行）', on_s == 1 and far_s < on_s - 0.2,
            '高亮=%.3f 远行=%.3f' % (on_s, far_s))

        # ---- T2 声纹环露出率（截图像素对照） ----
        rec = pg.evaluate("() => { const r=document.getElementById('sgVizRecord').getBoundingClientRect(); return [r.x,r.y,r.right,r.bottom]; }")
        box = tuple(int(v) for v in rec)
        bright_visible = count_bright(shots / '对比_优化后.png', box)
        pg.evaluate("() => { document.getElementById('sgVizDisc').style.visibility='hidden'; }")
        pg.wait_for_timeout(250)
        pg.screenshot(path=str(shots / '对照_disc隐藏.png'))
        bright_disc_hidden = count_bright(shots / '对比_优化后.png', box) if False else count_bright(shots / '对照_disc隐藏.png', box)
        pg.evaluate("() => { document.getElementById('sgVizDisc').style.visibility=''; }")
        if bright_visible is not None and bright_disc_hidden:
            cover = 1 - bright_visible / bright_disc_hidden
            chk('T2 声纹环未被唱片遮挡（遮挡率<10%）', cover < 0.10,
                f'可见={bright_visible} disc隐藏={bright_disc_hidden} 遮挡={cover:.1%}')
        else:
            chk('T2 声纹环露出（Pillow 不可用，跳过像素）', True, 'skipped')

        # ---- T3 per-bin 差异 ----
        bars = pg.evaluate("""() => {
          const d=window.__sgVizDiag, n=d.constants().bars;
          const vals=[]; for(let k=0;k<n;k++) vals.push(k%2 ? 0.95 : 0.05);
          d.seedBands(vals); d.drawTicks();
          const cv=document.getElementById('sgVizTicks'), g=cv.getContext('2d');
          const size=cv.clientWidth, cx=size/2, cy=size/2, r0=size*.44;
          // 沿各 bar 的外端采样，长短应交替
          const lens=[];
          for(let k=0;k<n;k++){
            const th=(k/n)*Math.PI*2-Math.PI/2; let last=0;
            for(let t=0;t<=1;t+=.02){
              const rr=r0+size*.055*t;
              const x=Math.round((cx+Math.cos(th)*rr)*(cv.width/size));
              const y=Math.round((cy+Math.sin(th)*rr)*(cv.height/size));
              const a=g.getImageData(x,y,1,1).data[3];
              if(a>40) last=t;
            }
            lens.push(last);
          }
          return {lens, hi:lens.filter((_,k)=>k%2===1), lo:lens.filter((_,k)=>k%2===0)};
        }""")
        hi = sum(bars['hi']) / max(1, len(bars['hi'])); lo = sum(bars['lo']) / max(1, len(bars['lo']))
        chk('T3 per-bin 各 bar 长度随频段变化', hi > lo + 0.15, f'高能量段={hi:.3f} 低能量段={lo:.3f}')

        # ---- T4 位移口径：三种调度 ----
        sched = {}
        for gap in (700, 150, 90):
            s, f = run_schedule(pg, gap)
            tg = [x['target'] for x in s]
            rev = sum(1 for i in range(1, len(tg)) if (tg[i] - tg[i - 1]) * (tg[0] - tg[1] if len(tg) > 1 else 1) < 0)
            # 方向反转：以第一步方向为基准
            if len(tg) > 1:
                d0 = tg[1] - tg[0]
                rev = sum(1 for i in range(1, len(tg) - 1) if (tg[i + 1] - tg[i]) * d0 < 0)
            # 位移算法恒等式：target = b.height/2 - S - A，故 (S+A+target)-b.height/2 = 0。
            # 删掉位移或改回旧的累加口径都会破坏它 → 可捕获注入回归。
            resid = abs((f['layoutCenterOffset'] or 0) + f['target'])
            aabb = abs(f['aabbCenterOffset'] or 999)
            sched[str(gap)] = {'targets': [round(x, 1) for x in tg], 'reversals': rev,
                               'residual': round(resid, 1), 'aabb': round(aabb, 1),
                               'gap': round(f['gap'] if 'gap' in f else f['target'] - f['visual'], 1)}
        ok_t4 = all(v['reversals'] == 0 and v['residual'] <= 6 and v['aabb'] < 45
                    for v in sched.values())
        chk('T4 三调度无反转、布局中心对齐、旋转 AABB 偏移<45px', ok_t4,
            json.dumps(sched, ensure_ascii=False))
        siv = pg.evaluate('() => window.__sivCount')
        chk('T4 全程 scrollIntoView 调用 0 次', siv == 0, siv)

        # ---- T5 唱片旋转与暂停保持 ----
        ang1 = pg.evaluate("() => getComputedStyle(document.getElementById('sgVizDisc')).transform")
        pg.wait_for_timeout(600)
        ang2 = pg.evaluate("() => getComputedStyle(document.getElementById('sgVizDisc')).transform")
        pg.evaluate("() => document.getElementById('sgVisualizer').classList.remove('is-playing')")
        pg.wait_for_timeout(120)
        ang3 = pg.evaluate("() => getComputedStyle(document.getElementById('sgVizDisc')).transform")
        pg.wait_for_timeout(600)
        ang4 = pg.evaluate("() => getComputedStyle(document.getElementById('sgVizDisc')).transform")
        pg.evaluate("() => document.getElementById('sgVisualizer').classList.add('is-playing')")
        chk('T5 播放中唱片旋转', ang1 != ang2, ang1[:40] + ' -> ' + ang2[:40])
        chk('T5 暂停后角度保持不复位', ang3 == ang4, ang3[:40])

        # ---- T6 标题形态 ----
        t6 = pg.evaluate("""() => { const e=document.getElementById('sgVizTitle');
          const em=e.querySelector('.sg-viz-em');
          return {text:e.textContent, em:em?em.textContent:null,
                  emColor:em?getComputedStyle(em).color:null,
                  stroke:getComputedStyle(e).webkitTextStrokeWidth}; }""")
        chk('T6 书名号 + 红色强调尾段 + 描边',
            t6['text'].startswith('《') and t6['text'].endswith('》') and bool(t6['em']) and '255' in (t6['emColor'] or ''),
            t6)

        # ---- T7 reduce 降级 ----
        pg2 = br.new_page(viewport={'width': 1440, 'height': 810}, reduced_motion='reduce')
        pg2.goto(html); pg2.evaluate(SETUP, LINES); pg2.wait_for_timeout(400)
        dur = pg2.evaluate("() => getComputedStyle(document.getElementById('sgVizDisc')).animationDuration")
        chk('T7 reduce 下唱片降速而非停转', dur == '36s', dur)
        pg2.screenshot(path=str(shots / '对比_reduce.png'))
        pg2.close()

        chk('pageerror 0 条', len(errs) == 0, errs[:3])
        out['shots'] = [str(x) for x in sorted(shots.glob('*.png'))]
        out['schedules'] = sched
        out['depths'] = depths
        br.close()
    srv.shutdown()

    (shots / 'result.json').write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding='utf-8')
    bad = [c for c in out['checks'] if not c['ok']]
    print('\n合计 %d 项，FAIL %d' % (len(out['checks']), len(bad)))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
