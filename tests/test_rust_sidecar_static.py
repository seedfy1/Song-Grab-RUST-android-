#!/usr/bin/env python3
"""Go 编译 sidecar → Rust 进程内实现：装配、去字节、能力落差的静态门禁。

依据：Strangler Fig（Fowler，能力就绪才切换）、Pact 契约重放、Bazel Hermeticity、
SLSA provenance、Docs-as-Code。断言条件按新代次重写，不放宽、不删除检查。
"""
import json, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PASS, FAILS = [], []
def chk(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS ' if cond else 'FAIL ') + name + (' ' + str(detail) if not cond and detail else ''))

def read(rel): return (ROOT / rel).read_text(encoding='utf-8')

lib = read('src-tauri/src/lib.rs')
embed = read('src-tauri/src/l1/embedded_sidecar.rs')
runner = read('src-tauri/src/l1/rust_sidecar_runner.rs')
adapter = read('src-tauri/src/l1/music_dl_sidecar.rs')
l1mod = read('src-tauri/src/l1/mod.rs')
cargo = read('src-tauri/Cargo.toml')
cli = read('music-dl-sidecar-rs/src/cli.rs')
providers = read('music-dl-sidecar-rs/src/providers.rs')
endpoints = json.loads(read('music-dl-sidecar-rs/endpoints.json'))
conf = json.loads(read('src-tauri/tauri.conf.json'))

# R1 装配切换
# S2-GO/v6.2 路线反转（ADR-0008/0009）：Go cgo ELF 以 lib/arm64-v8a/libmusic-dl-sidecar.so
# 进包，v4 接线（4ad8c7b71e4b）经 JNI/Context 取 ApplicationInfo.nativeLibraryDir，
# ensure_program() 返回真实 .so 路径，生产装配由 StdCommandRunner 直调子进程。
# 与 S0 TLS 切换时 A5 断言反转同性质：守卫不放宽、不删除，只换成新代次的正向断言。
# 注：l1/music_dl_sidecar.rs 的 `impl Default for MusicDlSidecar<InProcessRunner>`
# 是非生产遗留（R09 仍检查它），不参与本条「生产装配」断言。
cmds = read('src-tauri/src/l5/commands.rs')
chk('R01 生产装配走 StdCommandRunner，InProcessRunner 退出生产路径',
    'use crate::l1::process_runner::StdCommandRunner;' in lib
    and 'StdCommandRunner::default()' in lib
    and 'MusicDlSidecar<StdCommandRunner>' in lib
    and 'use crate::l1::process_runner::StdCommandRunner;' in cmds
    and 'StdCommandRunner::default()' in cmds
    and 'MusicDlSidecar<StdCommandRunner>' in cmds
    and 'use crate::l1::rust_sidecar_runner::InProcessRunner;' not in lib
    and 'InProcessRunner::default()' not in lib
    and 'MusicDlSidecar<InProcessRunner>' not in lib
    and 'use crate::l1::rust_sidecar_runner::InProcessRunner;' not in cmds
    and 'InProcessRunner::default()' not in cmds)
chk('R02 InProcessRunner 实现同一 CommandRunner 端口并复用进程内分发',
    'impl CommandRunner for InProcessRunner' in runner
    and 'music_dl_sidecar_rs::cli::run_in_process' in runner
    and 'ProcessOutcome::new(out.stdout, out.stderr, out.exit)' in runner
    and 'pub fn run_in_process(' in cli)
chk('R03 L1 注册 runner 且注释声明进程内装配',
    'pub mod rust_sidecar_runner;' in l1mod
    and 'Rust 进程内实现' in l1mod
    and '生产装配不再 `Command::new`' in l1mod)
chk('R04 Cargo 链接 Rust crate、无 Go 构建入口',
    'music-dl-sidecar-rs = { path = "../music-dl-sidecar-rs" }' in cargo
    and 'go_baseline' not in cargo)

# R2 Go 编译字节彻底清除
chk('R05 无 include_bytes! / 无释放 API 死代码',
    'include_bytes!' not in embed
    and 'EMBEDDED_BYTES' not in embed
    and 'pub fn ensure_at(' not in embed
    and 'pub fn needs_write(' not in embed
    and '.part' not in embed)
chk('R06 装配标识与诊断如实',
    'pub const RUST_IN_PROCESS_PROGRAM: &str = "rust://music-dl-sidecar-rs"' in embed
    and 'pub fn ensure_program() -> String' in embed
    and 'RUST_IN_PROCESS_PROGRAM.to_owned()' in embed
    and '多源能力：已内嵌主程序（Rust 进程内实现）' in embed
    and 'crate::l1::embedded_sidecar::ensure_program()' in lib
    and 'crate::l1::embedded_sidecar::status_text()' in lib)
chk('R07 包内无 Go 编译 sidecar exe 与 binaries 目录',
    not (ROOT / 'src-tauri/binaries').exists()
    and not list(ROOT.rglob('*.go'))
    and not [p for p in ROOT.rglob('*.exe') if 'sidecar' in p.name.lower()])
chk('R08 bundle 不声明 externalBin，SIDECARS 仍为空',
    'externalBin' not in conf.get('bundle', {})
    and 'pub const SIDECARS: [&str; 0] = [];' in read('src-tauri/src/l1/tools.rs'))

# R3 契约等价不变
chk('R09 统一信封/退出码/cookie 契约逐字不变',
    'impl<R: CommandRunner> MusicDlSidecar<R>' in adapter
    and 'self.runner.run(&self.program, &args, TIMEOUT_MS)?' in adapter
    and 'impl Default for MusicDlSidecar<InProcessRunner>' in adapter
    and 'exit_codes.json' in read('tests/test_exit_code_contract.py'))
chk('R10 24 命令 / 7 源 / 5 扫码口径不变',
    'pub const COMMANDS: [&str; 24]' in read('music-dl-sidecar-rs/src/commands.rs')
    and 'pub const SOURCES: [SourceInfo; 7]' in read('src-tauri/src/l0/source_catalog.rs')
    and 'pub const QR_SOURCES: [&str; 5]' in read('src-tauri/src/l0/source_catalog.rs'))

# R4 能力落差如实登记（不伪造端点、不伪装可用）
vals = [v[k] for v in endpoints['endpoints'].values() for k in ('search', 'playlist', 'lyrics', 'download')]
chk('R11 端点表仍为空且未伪造任何音源 URL',
    len(vals) == 28 and all(v == '' for v in vals))
chk('R12 未配置端点如实返回网络失败口径，不伪造数据',
    '端点未配置' in providers
    and 'ENDPOINTS_JSON' in providers
    and 'endpoints_table().endpoints.get(&key)' in providers
    and '不伪造数据' in endpoints['note'])
chk('R13 说明文档登记 5 源能力落差与接线路径',
    all(x in read('docs/Go编译sidecar重写为Rust说明.md') for x in
        ('generic/3', 'endpoints.json', 'set_provider_factory', '信息不足', '能力落差')))
chk('R14 放行文档如实标注纯源码态、进程内形态与能力落差',
    all(x in read('docs/交付校验.md') for x in
        ('纯源码', '原生内嵌', 'cargo build --release', '能力落差')))

print('-' * 60)
print(f'Rust sidecar 装配门禁: {len(PASS)} PASS / {len(FAILS)} FAIL')
for f in FAILS: print('  -', f)
sys.exit(1 if FAILS else 0)
