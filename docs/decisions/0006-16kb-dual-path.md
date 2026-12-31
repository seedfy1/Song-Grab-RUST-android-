# ADR-0006 16 KB 对齐采用双路径（修正 v3 单路径）

- status: accepted（修正 v3）· date: 2026-12-31
- 关联：`DR-03`、`F-01`~`F-04`、`F-22`

## Context
v3 只写"16KB 的 RUSTFLAGS 必须走环境变量"。官方口径是**编译侧与打包侧两件独立的事**，且 NDK r28+ 已默认编译侧 16KB 对齐。

## Decision
- NDK ≥ r28：编译侧不设 RUSTFLAGS；仍做 AGP 8.5.1+ uncompressed `.so` / `zipalign -c -P 16` / `check_elf_alignment.sh = ALIGNED` 三项打包侧验证。
- NDK ≤ r27：才用 `RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"`，且**必须环境变量**；同时验证 `GNU_RELRO` 段末 0x4000 对齐（否则 16KB 设备写相邻 `.data` 触发 SIGSEGV）。
- 首选 r28+；Play 要求 2025-11-01 起生效、2027-02-01 起不支持 16KB 的更新不能发布。

## Consequences
- 好：少一个环境变量坑；`ring` 的 C/汇编由 NDK clang 接线解决，与 S0 探针实证一致。
- 坏：仍需真机 16KB 页设备回归（S10）。

## Confirmation
G4 九项里的 `zipalign -c -P 16` 与 `ALIGNED`；S10 16KB 页设备不 SIGSEGV。
