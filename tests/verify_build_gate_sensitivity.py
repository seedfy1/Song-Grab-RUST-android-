#!/usr/bin/env python3
"""编译期门禁的注入回归自敏感性验证：把已修复项逐条改回旧版，确认门禁会转红。

用法：python3 tests/verify_build_gate_sensitivity.py
只读产品文件；所有变异写入临时目录副本。
依据：Bazel Test Encyclopedia / 变异测试口径——断言必须能捕获语义回归。
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
GATE = APP / 'tests/test_build_gate_static.py'


def run(root):
    env = dict(os.environ)
    env['SG_BUILD_GATE_ROOT'] = str(root)
    p = subprocess.run([sys.executable, str(GATE)], env=env, capture_output=True, text=True, timeout=60)
    fails = re.findall(r'^FAIL  (\S+)', p.stdout, re.M)
    return p.returncode, fails, p.stdout


def mutate(root, rel, a, b):
    f = root / rel
    s = f.read_text(encoding='utf-8')
    assert a in s, '变异点未命中: ' + rel + ' :: ' + a[:60]
    f.write_text(s.replace(a, b, 1), encoding='utf-8')


CASES = [
    ('C1 Cargo 缺 protocol-asset', 'src-tauri/Cargo.toml',
     'features = ["tray-icon", "protocol-asset"]', 'features = ["tray-icon"]', 'G1'),
    ('C2 Accessor 旧 unwrap_or("")', 'src-tauri/src/l1/local_library.rs',
     't.title().map(|v| v.into_owned()).unwrap_or_default(),', 't.title().unwrap_or("").to_owned(),', 'G6'),
    ('C3 props.file_type() 回退', 'src-tauri/src/l1/local_library.rs',
     'format: format!("{:?}", tagged.file_type()),', 'format: format!("{:?}", props.file_type()),', 'G7'),
    ('C4 裸常量断言回退', 'src-tauri/src/l5/desktop_commands.rs',
     'const { assert!(MINI_W < 500.0 && MINI_H < 300.0); };',
     'assert!(MINI_W < 500.0 && MINI_H < 300.0);', 'G9'),
    ('C5 bool_assert_comparison 回退', 'src-tauri/src/l5/outcome.rs',
     'assert_eq!(value["ok"].as_bool(), Some(true));', 'assert_eq!(value["ok"], true);', 'G11'),
    ('C6 放行页旧数字漂移', 'docs/交付校验.md',
     '38** 个 SVG symbol', '37** 个 SVG symbol', 'G13'),
    ('C7 注释组数回退 8 类', 'tests/test_visual_behavior.py',
     '注入 7 组语义回归', '注入 8 类语义回归', 'G18'),
]


def main():
    ok = True
    with tempfile.TemporaryDirectory() as td:
        base = Path(td) / 'base'
        shutil.copytree(APP, base, ignore=shutil.ignore_patterns('__pycache__', '*.pyc'))
        rc, fails, _ = run(base)
        print('基线（完整副本）: rc=%d FAIL=%s' % (rc, fails))
        if rc != 0:
            print('FAIL 基线本身不通过'); return 1
        for tag, rel, a, b, expect in CASES:
            mut = Path(td) / tag.split()[0]
            if mut.exists(): shutil.rmtree(mut)
            shutil.copytree(base, mut, ignore=shutil.ignore_patterns('__pycache__', '*.pyc'))
            mutate(mut, rel, a, b)
            rc, fails, out = run(mut)
            caught = rc != 0 and expect in fails
            print(('PASS  ' if caught else 'FAIL  ') + tag + ' 被门禁捕获' +
                  ('' if caught else ' | rc=%d FAIL=%s' % (rc, fails)))
            ok &= caught
    print('-' * 60)
    print('编译期门禁注入回归 %s（%d 组）' % ('全部被捕获' if ok else '存在漏网', len(CASES)))
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
