#!/usr/bin/env python3
"""本轮新增断言的注入敏感性检验：逐条把修复改回旧版，断言必须转红。

针对历次审查反复抓到的「源码字符串包含式假绿」问题。
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
ASSERTS = ['tests/test_viz_master_static.py', 'tests/test_visualizer_lyric_static.py']

CASES = [
    ('S1_位移改回过渡中getBoundingClientRect累加',
     [('src/player.js',
       "  const b = box.getBoundingClientRect();\n  const S = track.offsetTop - box.offsetTop;   // 二者 offsetParent 同为 .sg-viz-inner\n  const A = active.offsetTop + active.offsetHeight / 2;\n  const shift = b.height / 2 - S - A;\n  box.style.setProperty('--viz-shift', shift.toFixed(1) + 'px');",
       "  const r = active.getBoundingClientRect(), b = box.getBoundingClientRect();\n  const delta = (r.top + r.height / 2) - (b.top + b.height / 2);\n  const cur = Number.parseFloat(box.style.getPropertyValue('--viz-shift')) || 0;\n  box.style.setProperty('--viz-shift', (cur - delta).toFixed(1) + 'px');")]),
    ('S2_删perspective',
     [('src/icon-buttons.css', '  perspective:900px;perspective-origin:72% 38%', '  perspective:none')]),
    ('S3_canvas声纹环退回div静态刻度',
     [('src/index.html', '<canvas class="sg-viz-ticks" id="sgVizTicks" aria-hidden="true"></canvas>',
       '<div class="sg-viz-ticks" aria-hidden="true"></div>'),
      ('src/player.js', 'function vizDrawTicks()', 'function vizDrawTicks_DISABLED()')]),
    ('S4_删显式景深scale',
     [('src/player.js', "    el.style.setProperty('--viz-scale', (1 - dist * 0.055).toFixed(3));\n", '')]),
    ('S5_斜轴递进退回等距竖列',
     [('src/player.js', '  const raw = VIZ_CENTER_BASE - d * VIZ_SKEW_STEP - dist * VIZ_CENTER_PULL;',
       '  const raw = VIZ_CENTER_BASE;')]),
    ('S6_删attack_decay非对称平滑',
     [('src/player.js', '      vizBands[k] = prev + (raw - prev) * (raw > prev ? VIZ_ATTACK : VIZ_DECAY);',
       '      vizBands[k] = raw;')]),
    ('S7_退出不取消RAF',
     [('src/player.js', "  if (state.vizRaf) { cancelAnimationFrame(state.vizRaf); state.vizRaf = 0; }", '  state.vizRaf = 0;')]),
    ('S8_perbin退回单一标量energy',
     [('src/player.js', 'function vizBuildBinMap(binCount)', 'function vizBuildBinMap_DISABLED(binCount)')]),
    ('S9_删整行刚体倾斜',
     [('src/player.js', "    el.style.setProperty('--viz-rot', (-VIZ_ROT).toFixed(2) + 'deg');", '')]),
    ('S10_删中心收拢并放大倾斜角',
     [('src/player.js', 'const VIZ_CENTER_PULL = 20;', 'const VIZ_CENTER_PULL = 0;'),
      ('src/player.js', 'const VIZ_CENTER_BASE = -48;', 'const VIZ_CENTER_BASE = 0;'),
      ('src/player.js', 'const VIZ_ROT = 4.5;', 'const VIZ_ROT = 8;')]),
    ('S11_删grid固定行高使唱片被歌词挤下去',
     [('src/icon-buttons.css', 'grid-template-rows:minmax(0,1fr)', '')]),
    ('S12_唱片上移量归零',
     [('src/icon-buttons.css', '--viz-record-rise:50px;', '--viz-record-rise:0px;')]),
]


def run_asserts(root):
    """返回 (失败数, 命中的断言名列表)"""
    hits = []
    for a in ASSERTS:
        r = subprocess.run([sys.executable, str(root / a)], capture_output=True, text=True, timeout=120)
        if r.returncode != 0:
            for line in (r.stdout + r.stderr).splitlines():
                if line.startswith('FAIL'):
                    hits.append(a.split('/')[-1] + ':' + line[6:60])
    return len(hits), hits


def main():
    tmp = Path(tempfile.mkdtemp(prefix='viz_sens_'))
    base = tmp / 'base'
    shutil.copytree(APP, base, ignore=shutil.ignore_patterns('viz_master_shots', 'viz_shots', '__pycache__'))
    n0, h0 = run_asserts(base)
    print('基线断言失败数:', n0, h0[:3])
    if n0:
        print('基线本身不绿，终止')
        return 1

    bad = []
    for tag, pairs in CASES:
        d = tmp / tag
        shutil.copytree(base, d)
        applied = True
        for rel, old, new in pairs:
            f = d / rel
            t = f.read_text(encoding='utf-8')
            if old not in t:
                applied = False
                print('  注入未命中:', tag, rel)
                break
            f.write_text(t.replace(old, new, 1), encoding='utf-8')
        if not applied:
            bad.append((tag, '变异点未命中'))
            continue
        n, hits = run_asserts(d)
        ok = n > 0
        print(('  PASS ' if ok else '  FAIL ') + tag + ('  转红断言: ' + '; '.join(hits[:3]) if ok else '  断言仍全绿（假绿）'))
        if not ok:
            bad.append((tag, '断言未转红'))
    shutil.rmtree(tmp, ignore_errors=True)
    print('-' * 60)
    if bad:
        print('失败 %d 组：%s' % (len(bad), bad))
        return 1
    print('注入敏感性检验全部通过（%d 组语义回归均被捕获）' % len(CASES))
    return 0


if __name__ == '__main__':
    sys.exit(main())
