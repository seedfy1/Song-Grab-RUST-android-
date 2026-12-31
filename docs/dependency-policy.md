# 依赖黑名单 / TLS 口径 / build_id 注入（Δ-10 / Δ-03）

## 1. 本包 S0 的唯一源码行为变更：TLS 口径

**实测**（会话 G0 探针）：原 `src-tauri/Cargo.toml` 与 `music-dl-sidecar-rs/Cargo.toml` 都是
```toml
ureq = { version = "2", features = ["native-tls"] }   # 或 ["json","native-tls"]
```
依赖链 `ureq 2.12.1 → native-tls 0.2.18 → openssl-sys 0.9.119`；`cargo check --target aarch64-linux-android --locked` 以
`Could not find directory of OpenSSL installation` 失败（pkg-config 不支持交叉编译）。

**改为**
```toml
ureq = { version = "2", features = ["tls"] }          # rustls + 编译期内嵌根集
ureq = { version = "2", features = ["json", "tls"] }
```
改后同一个 check 收敛到**同一条 NDK 工具链接线**（`ring` 的 C/汇编）；不同环境进度会先撞上不同缺口：
- 产出端 Linux x86_64 首轮探针：`cc-rs: failed to find tool "aarch64-linux-android-ar"`
- 执行端 aarch64 宿主（装宿主 gcc 解决 `linker 'cc' not found` 后，依赖解析全通过、无 openssl）：`cc-rs: failed to find tool "aarch64-linux-android-clang"`

**不是"ar 改成 clang"，而是 ar 与 clang 都必须由 NDK 的 `toolchains/llvm/prebuilt/*/bin` 提供**；出现哪个报错只取决于编译推进到哪一步。这实证了 v4 R-01 与 DR-03：**rustls 路线比 native-tls 轻得多**（后者还要 arm64 OpenSSL sysroot），残留问题只是工具链接线，TLS 方向本身无问题。

**连带改动（必须，否则桌面门禁回归）**：`tests/test_m3_prefetch_static.py` 的 A5 断言原硬编码 `native-tls` 行，已改为检查 rustls 口径并反向断言 `native-tls` 不在 Cargo.toml，保留"零新增 crate"语义。这与前面 Q29~Q39 的"清理过时断言"同类。

## 2. 依赖黑名单（Android 目标不允许进入）

| 禁用 | 理由 | 守卫 |
|---|---|---|
| `openssl` / `openssl-sys` / `native-tls` | 交叉编译需 arm64 OpenSSL sysroot；与 rustls 口径冲突 | `deny.toml [bans]`、G0 `cargo deny check bans` |
| 任何预编译 sidecar / `externalBin` / `include_bytes!` 自释放 | v3/v4 的 Rust 进程内路线（INV-06、R 系列门禁） | 既有 14 架构门禁 + 39 等价性 |
| 完整 OTel SDK / Collector | 会重新触发 C 依赖面；只借 W3C 传播规范 | ADR-0007 |
| 未登记的 git 依赖 / 通配符版本 | 供应链不可复现 | `deny.toml [sources] / [bans].wildcards` |

`ring` **不禁用**：rustls 的 provider 需要它，其 C/汇编由 NDK clang 接线解决（`AR_*`/`CC_*` 模板见 `scripts/check-android-target.sh`）。

## 3. 供应链控制栈（Δ-10）
`Cargo.lock → cargo-audit(RustSec) → cargo-deny(advisory/license/ban/source) → cargo-vet(审计信任) → CycloneDX SBOM / provenance`。
工具跑过 ≠ 依赖安全；例外登记 `deny.exceptions.md`（owner / rationale / profile / 补偿控制 / expiry）。
G4 加 SBOM 与 `THIRD_PARTY_NOTICES` 一致性；发布前 `cargo-semver-checks`。

## 4. build_id 注入（Δ-03）
`build_id = <commit>-<version_pins_hash>-<abi>`，由 `scripts/inject-build-id.sh` 计算。
- S0：写 `artifacts/build-meta.json`、日志每条事件的 `build_id` 字段、归档目录名
- S1 起：同一值写入 `AndroidManifest` 的 `feiyu.build_id` meta-data 与 APK 文件名
- 崩溃符号化按此值匹配 `artifacts/<build_id>/` 四件套（APK / unstripped `.so` / mapping.txt / version-pins.json），对应 Sentry/Bugly 的 UUID 口径
- 作用：工单贴 build_id 即可复原环境，`ndk-stack -sym` 与 `git bisect run` 都有锚点
