#!/usr/bin/env python3
"""反向锁的注入敏感性：把紧凑视图入口逐条加回来，断言必须转红。

防止「断言只写 not in 但变异点没命中」这类假绿。
"""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
ASSERTS = ['tests/test_compact_removal_static.py', 'tests/test_shortcuts_static.py',
           'tests/test_window_mini_static.py']

CASES = [
    ('C1_加回紧凑视图按钮',
     [('src/index.html', 'id="plBtnAppleMini"',
       'id="plBtnMini" aria-pressed="false" aria-label="紧凑视图" title="紧凑视图">紧凑视图</button>\n                    <button type="button" class="sg-btn sg-btn-sm sg-ico-btn" id="plBtnAppleMini"')]),
    ('C2_加回紧凑状态与切换函数',
     [('src/player.js', 'const state = {', 'const state = {\n  compact: false,'),
      ('src/player.js', 'async function maybePrefetchNext()',
       'function toggleCompactView() { state.compact = !state.compact; }\nasync function maybePrefetchNext()')]),
    ('C3_加回紧凑CSS规则',
     [('src/player.css', '/* ---------- 常驻播放控制台',
       '#playerView.is-compact .sg-pl-side{display:none}\n/* ---------- 常驻播放控制台')]),
    ('C4_加回KeyE快捷键',
     [('src/player.js', "  { code: 'KeyF',",
       "  { code: 'KeyE',        key: 'E',     action: 'compact',        btn: 'plBtnMini',           desc: '紧凑视图' },\n  { code: 'KeyF',")]),
]


def run_asserts(root):
    hits = []
    for a in ASSERTS:
        r = subprocess.run([sys.executable, str(root / a)], capture_output=True, text=True, timeout=120)
        if r.returncode != 0:
            for line in (r.stdout + r.stderr).splitlines():
                if line.startswith('FAIL'):
                    hits.append(a.split('/')[-1] + ':' + line[6:70])
    return len(hits), hits


def main():
    tmp = Path(tempfile.mkdtemp(prefix='compact_sens_'))
    base = tmp / 'base'
    shutil.copytree(APP, base, ignore=shutil.ignore_patterns('__pycache__', 'viz_shots', 'viz_master_shots'))
    n0, h0 = run_asserts(base)
    print('基线断言失败数:', n0, h0[:3])
    if n0:
        print('基线不绿，终止'); return 1
    bad = []
    for tag, pairs in CASES:
        d = tmp / tag
        shutil.copytree(base, d)
        applied = True
        for rel, old, new in pairs:
            f = d / rel; t = f.read_text(encoding='utf-8')
            if old not in t:
                applied = False; print('  注入未命中:', tag, rel); break
            f.write_text(t.replace(old, new, 1), encoding='utf-8')
        if not applied:
            bad.append((tag, '变异点未命中')); continue
        n, hits = run_asserts(d)
        ok = n > 0
        print(('  PASS ' if ok else '  FAIL ') + tag + (('  转红: ' + '; '.join(hits[:3])) if ok else '  仍全绿（假绿）'))
        if not ok: bad.append((tag, '断言未转红'))
    shutil.rmtree(tmp, ignore_errors=True)
    print('-' * 60)
    if bad:
        print('失败 %d 组：%s' % (len(bad), bad)); return 1
    print('紧凑视图移除反向锁注入敏感性全部通过（%d 组语义回归均被捕获）' % len(CASES))
    return 0


if __name__ == '__main__':
    sys.exit(main())
