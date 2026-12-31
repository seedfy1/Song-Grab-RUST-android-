# 版本钉选（DR-01：由代码倒推，禁手写臆测）

> S0 产出第 1 项。本表是 `build_id` 的输入之一（`version_pins_hash`），也是 `tauri android init` 后覆盖模板值的唯一依据。
> 标注：`[F]` 本会话实测 / `[U]` 待你侧编译环境回填 / `[R]` 决策。

## 1. 从源码直接读出（[F]）

| 项 | 值 | 证据 |
|---|---|---|
| package | `songgrab` 1.0.5 | `src-tauri/Cargo.toml` |
| lib crate-type | `staticlib, cdylib, rlib`（**已含 cdylib**，Android JNI 形态无需改） | 同上 |
| edition | 2021 | 同上 |
| declared MSRV | **1.89** | `rust-version = "1.89"`（两处 Cargo.toml） |
| tauri（锁定） | **2.13.1** | `src-tauri/Cargo.lock` → `name = "tauri"` |
| tauri-build | 2 | `src-tauri/Cargo.toml` |
| ureq（锁定） | **2.12.1** | `Cargo.lock`；本包把 feature 从 `native-tls` 改为 `tls`(rustls)，见 `docs/dependency-policy.md` |
| 我侧自检工具链 | rustc / cargo **1.101.0** | `rustc -V`，≥1.94（满足 `tauri-plugin-log` 的 MSRV） |
| Android targets（我侧已装） | 4/4 | `rustup target list --installed` |

> **重要**：资料里写过的 `tauri 2.12.7` / `tauri-cli 2.12.6` 是社区 2026-11 的钉版，**本仓实际是 2.13.1**。DR-01 的作用就是防止把外部版本表当成本仓事实。

## 2. 决策值（[R]，已定）

| 项 | 值 | 依据 |
|---|---|---|
| minSdk | 24 | Tauri 官方下限 / v4 F-06 |
| targetSdk / compileSdk | **36** | DR-02：Play 硬要求 API 36+（2026-08-31），模板若给 37 则在 S1 覆盖回 36 并单列工单 |
| versionCode | `major*1000000 + minor*1000 + patch`，受控递增 | v4 F-06 / G4 |
| TLS | ureq 2 `"tls"` = rustls + 编译期内嵌根集；**禁 native-tls / openssl** | Δ-10 / v4 R-01 / 本会话 G0 探针实证 |
| crate-type | 保持现有 cdylib，不新增 crate | v3 裁决「不拆 crate」 |
| jni crate | 0.21、`Java_<pkg>_<Class>_<method>` | Tauri 官方移动插件指南 |
| Media3 | ≥ 1.6.0（含前台态 10 分钟语义、`pauseAllPlayersAndStopSelf`） | v4 F-08 / S11 |
| 日志插件 | `tauri-plugin-log`（要求 Rust ≥ **1.94**） | Tauri 官方 Logging |

## 3. 16KB 双路径（DR-03）

| NDK | 编译侧 | 打包侧（两者独立） |
|---|---|---|
| r28+ | 默认 16KB 对齐，**不设 RUSTFLAGS** | AGP 8.5.1+ uncompressed `.so`、`zipalign -c -P 16`、`check_elf_alignment.sh = ALIGNED` |
| r27 及以下 | `export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"`（**必须环境变量**，写 `.cargo/config.toml` 会被 Tauri CLI 覆盖静默失效） | 同上 |

首选 r28+，少一个环境变量坑。

## 4. 自检子命令钉版（A 侧）

`cargo-ndk 4.1.2`、`cargo-nextest ≥0.9.150`、`cargo-deny 0.20.2`、`cargo-audit 0.22.2`、`cargo-vet 0.10.2`、`cargo-cyclonedx`、`cargo-machete`、`cargo-semver-checks`、`insta 1.47.2`、`sccache 0.18.0`、`cargo-watch`。

## 5. `[U]` 待你侧回填（不阻塞 S0 出包）

| 项 | 需要的值 | 影响 |
|---|---|---|
| JDK | 17 或 25（现有 11.0.33.1 不够 Gradle 9 / Kotlin 2） | 构建 |
| NDK | 版本 + `toolchains/llvm/prebuilt/*/bin` 绝对路径 | DR-03 分支、G0 的 `AR_*`/`CC_*` |
| SDK | Platform 36 / Build-Tools / Platform-Tools / cmdline-tools 是否齐 | S1 合并 manifest |
| Gradle / AGP / Kotlin | 由**你侧 `tauri-cli` 模板**倒推的实际钉值 | DR-01；官方 2.12 模板为 Gradle v9 + Kotlin v2，社区 2.12.6 模板钉 9.6.1 / 9.3.1 / 2.2.10，仅作候选 |
| L0–L3 职责各一句 | — | `docs/layer-map.md` 终稿 |

回填后把本表标 `[F]`、`docs/version-pins.md` 的 hash 变化会进入新 `build_id`，符合"同 build_id 可重建"要求。
