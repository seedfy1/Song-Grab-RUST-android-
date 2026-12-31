#!/usr/bin/env python3
"""可重放交付校验入口：接受外部 zip 路径，校验清单/编码标志/哈希/零 exe 与 Rust 进程内装配。

用法：python3 tests/verify_release.py <交付包.zip>
避免把「包大小/SHA」写死进包内断言造成自指假红；本脚本由发布者在包外对成品执行。
依据：PKWARE APPNOTE 6.3.0 bit 11、SLSA provenance、Reproducible Builds 清单可复现。
"""
import hashlib
import sys
import zipfile
from collections import Counter
from pathlib import Path

if len(sys.argv) != 2:
    print('用法: python3 tests/verify_release.py <交付包.zip>')
    sys.exit(2)
p = Path(sys.argv[1])
if not p.is_file():
    print('FAIL 包不存在', p); sys.exit(1)
z = zipfile.ZipFile(p)
ns = [n for n in z.namelist() if not n.endswith('/')]
non = [n for n in ns if any(ord(c) > 127 for c in n)]
bad_flag = [n for n in non if not z.getinfo(n).flag_bits & 0x0800]
exe = [n for n in ns if n.endswith('.exe')]
h = hashlib.sha256(p.read_bytes()).hexdigest()
crc = z.testzip()
# 同内容重复条目（mojibake 双名）检查
g = {}
for n in ns:
    g.setdefault(hashlib.sha256(z.read(n)).hexdigest(), []).append(n)
moji = lambda s: any(0x2500 <= ord(c) <= 0x259f or 0x400 <= ord(c) <= 0x4ff for c in s)
dups = {k: v for k, v in g.items() if len(v) > 1 and any(moji(n) for n in v)}
print('文件数', len(ns), '字节', p.stat().st_size, 'sha256', h)
print('testzip', crc, '非ASCII', len(non), '缺UTF8标志', len(bad_flag), bad_flag[:5])
print('exe', [(n, z.getinfo(n).file_size, hashlib.sha256(z.read(n)).hexdigest()[:16]) for n in exe])
print('mojibake 重复组', len(dups))
no_go = not any(n.endswith('.go') or n.endswith('go.mod') or n.endswith('go.sum')
                or n.startswith('music-dl-sidecar/') for n in ns)
print('Go 残留', '无' if no_go else '有')
# 原生内嵌形态：包内 0 个 exe，且装配面逐字可读（不只是清单存在）
def ztext(n):
    return z.read(n).decode('utf-8') if n in ns else ''
lib = ztext('src-tauri/src/lib.rs')
runner = ztext('src-tauri/src/l1/rust_sidecar_runner.rs')
embed = ztext('src-tauri/src/l1/embedded_sidecar.rs')
cargo = ztext('src-tauri/Cargo.toml')
inproc = ('use crate::l1::rust_sidecar_runner::InProcessRunner;' in lib
          and 'InProcessRunner::default()' in lib
          and 'impl CommandRunner for InProcessRunner' in runner
          and 'music_dl_sidecar_rs::cli::run_in_process' in runner
          and 'include_bytes!' not in embed
          and 'rust://music-dl-sidecar-rs' in embed
          and 'music-dl-sidecar-rs = { path = "../music-dl-sidecar-rs" }' in cargo)
print('Rust 进程内装配', 'OK' if inproc else 'FAIL', 'exe 数', len(exe))
ok = (crc is None and not bad_flag and not dups and len(exe) == 0 and no_go and inproc
      and 'src-tauri/src/l1/rust_sidecar_runner.rs' in ns
      and 'music-dl-sidecar-rs/src/cli.rs' in ns
      and 'music-dl-sidecar-rs/endpoint_evidence.json' in ns
      and 'music-dl-sidecar-rs/tests/equivalence_behavior.py' in ns
      and 'fixtures/go_baseline.json' in ns
      and 'tests/test_rust_sidecar_static.py' in ns
      and 'tests/test_endpoint_evidence_static.py' in ns
      and 'tests/test_go_baseline_fixture.py' in ns
      and 'tests/verify_release.py' in ns)
print('交付校验', 'PASS' if ok else 'FAIL')
sys.exit(0 if ok else 1)
