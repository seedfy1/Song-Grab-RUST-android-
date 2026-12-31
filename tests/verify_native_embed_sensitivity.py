#!/usr/bin/env python3
"""原生内嵌门禁敏感性：4 组语义回归，逐组证明门禁会转红，不是字符串假绿。

用法：python3 tests/verify_native_embed_sensitivity.py
每组把产品文件复制进临时目录做单点变异，再跑指定门禁；不改动产品文件。
"""
import shutil, subprocess, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GATES = ['tests/test_rust_sidecar_static.py',
         'tests/test_embedded_quality_static.py',
         'tests/test_ui_tauri_static.py']


def run_gate(root, rel):
    r = subprocess.run([sys.executable, str(root / rel)], capture_output=True, text=True, timeout=120)
    return r.returncode


def case(name, mutate, gates):
    with tempfile.TemporaryDirectory(prefix='sg_native_') as d:
        root = Path(d)
        # 只复制门禁需要的子树，保持 ROOT=parents[1] 口径
        for sub in ['src-tauri', 'music-dl-sidecar-rs', 'docs', 'tests', 'src', 'fixtures']:
            s = ROOT / sub
            if s.exists():
                shutil.copytree(s, root / sub)
        mutate(root)
        red = [g for g in gates if run_gate(root, g) != 0]
    ok = len(red) == len(gates)
    print(('PASS ' if ok else 'FAIL ') + name, '转红', len(red), '/', len(gates))
    return ok


def w(root, rel, fn):
    p = root / rel
    p.write_text(fn(p.read_text(encoding='utf-8')), encoding='utf-8')


CASES = [
    ('N1_装配回退到StdCommandRunner',
     lambda r: w(r, 'src-tauri/src/lib.rs',
                 lambda t: t.replace('use crate::l1::rust_sidecar_runner::InProcessRunner;',
                                     'use crate::l1::process_runner::StdCommandRunner;')
                           .replace('InProcessRunner::default()', 'StdCommandRunner::default()')),
     GATES[:1] + GATES[2:]),
    ('N2_恢复include_bytes字节注入',
     lambda r: w(r, 'src-tauri/src/l1/embedded_sidecar.rs',
                 lambda t: t + '\nconst EMBEDDED_BYTES: &[u8] = include_bytes!("../../binaries/x.exe");\n'),
     GATES[:2]),
    ('N3_删进程内runner分发',
     lambda r: w(r, 'src-tauri/src/l1/rust_sidecar_runner.rs',
                 lambda t: t.replace('music_dl_sidecar_rs::cli::run_in_process', 'music_dl_sidecar_rs::cli::run')),
     GATES[:1]),
    ('N4_multi_adapter回退到子进程',
     lambda r: w(r, 'src-tauri/src/l5/commands.rs',
                 lambda t: t.replace('fn multi_adapter(source: &str, _state: &AppState) -> MusicDlSidecar<InProcessRunner>',
                                     'fn multi_adapter(source: &str, _state: &AppState) -> MusicDlSidecar<StdCommandRunner>')
                           .replace('        InProcessRunner::default(),', '        StdCommandRunner::default(),')),
     GATES[2:]),
]

out = [case(n, m, g) for n, m, g in CASES]
print('-' * 60)
print(f'原生内嵌门禁敏感性: {sum(out)}/{len(out)} 组转红')
sys.exit(0 if all(out) else 1)
