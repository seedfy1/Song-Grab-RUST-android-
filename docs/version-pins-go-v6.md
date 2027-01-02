# 版本钉选 · S2-GO/v6（收口增量，不动既有 version-pins）

> 事实源：`工单-S2-GO-v5-执行端回交.md`。Go 独立根 `docs/version-pins.md`、
> Android 侧树 `docs/version-pins.md`、`version-pins-go-v3/v4/v5.md` 均不覆盖。

## 1. v5 基线（已达成，不再重跑）

| 项 | 值 |
|---|---|
| CI | `go-cgo-rebuild` run **53216478818** success，artifact `go-android-cgo-elf` id **18432730620**；分支 `go-cgo` head `ab75126bef` |
| 编译 | Go 1.25.1 / NDK **28.2.13676358 (r28c)** / `CC=aarch64-linux-android24-clang` / `CGO_ENABLED=1 GOOS=android GOARCH=arm64 GOPROXY=off GOFLAGS=-mod=mod` |
| cgo ELF | **`libmusic-dl-sidecar-cgo.so` 12,200,384 B / sha `006b6aa6dbc269234252f1790ca9169117e6a04c201be0fb0f21fa683ecb366c`**；ELF64 ET_DYN(PIE) / AArch64 / PT_INTERP `/system/bin/linker64` |
| 依赖形态 | `readelf -d` NEEDED = `liblog.so`,`libdl.so`,`libc.so`（bionic）；v2/v4 纯 Go 版 NEEDED=0；4×LOAD `p_align=0x4000`（16KB） |
| 真机 7 源 | **7/7 全部 `ok:true`、`error:null`、条数 3**，189–1617ms；`GODEBUG=netdns=2` 实证 `hostLookupOrder(api.bilibili.com) = cgo` |
| 门禁 | G9 **6/0/3**、G8 7/0/3、G7 7/0/2、`gate.sh G0 G1 G4 G5` **16 pass / 0 fail / 8 skipped+info**、`CONTRACTS_OK: 6`、`CODES=8 ADRs=8 MISSING=none` |
| 设备 | HONOR MAA-AN10 / Android 17 (API 37) / `arm64-v8a` / adb 34.0.4 无线调试 `10.10.10.33:37461`；**Shizuku 不需要** |
| 树 | Android 侧 `/root/w/gh` 本地 `177ffc5`、远端 main `bfe2e4a5d804…`；Go 独立根 `/root/w/go-base`（临时 git init 推 `go-cgo` 分支） |

## 2. v6 唯一变量

**生产装配 `InProcessRunner` → `StdCommandRunner` + `nativeLibraryDir`**，
把 v5 的 cgo ELF 打进 `jniLibs` 并让业务真走它；同时补
`FeiyuCore / FeiyuBridge / FeiyuPlayback` 三 tag 埋点使 G5-6 成立，
四证随 APK 重出复跑，复验 App 内 7 源与开窗回归项。

**为什么 v5 不算打通**（回执 §5/§8 如实边界）：`lib.rs:85-91` 与
`l5/commands.rs:674-677` 仍是 `InProcessRunner::default()`，
`ensure_program()` 的 nativeLibraryDir 路径被进程内 runner **忽略**；
v5 真机 7/7 是把 cgo ELF 推到 `/data/local/tmp` 直接跑出来的，
**未进 APK、未切 runner**，App 内「试搜」仍来自 Rust 进程内实现。

## 3. 切换锚点（产出端读真实源码实测，7 处）

| 文件 | 锚点 |
|---|---|
| `src-tauri/src/lib.rs` | `use crate::l1::rust_sidecar_runner::InProcessRunner;` → `use crate::l1::process_runner::StdCommandRunner;`；`SourceRouter<..., MusicDlSidecar<InProcessRunner>>` ×2（字段 + 函数签名）；`InProcessRunner::default(),` ×1 |
| `src-tauri/src/l5/commands.rs` | `use ...InProcessRunner;` → `use ...StdCommandRunner;`；`fn multi_adapter(...) -> MusicDlSidecar<InProcessRunner>`；`InProcessRunner::default(),` |

`StdCommandRunner` 实现本就在 `l1/process_runner.rs`（`Command::new` 唯一允许点），
`MusicDlSidecar<StdCommandRunner>` 有 Default impl；切完 `for_source` 的
`program` 才真正传给 `Command::new(program)`，v4 接线的 nativeLibraryDir 路径生效。
**零新增 crate 依赖，不动 Cargo.toml / Cargo.lock。**

## 4. 三 tag 埋点口径

树内**无 tauri-plugin-log**（S1/v3 曾删 `log:default` 因插件未装）。
v6 用 `#[cfg(target_os="android")]` 直接 `extern "C"` 调 bionic `__android_log_write`
（`ANDROID_LOG_INFO=4`），非 android 退化为 `eprintln!`，零新增依赖：
`FeiyuCore` ← `music_dl_sidecar::call()`；`FeiyuBridge` ← `multi_adapter()`；
`FeiyuPlayback` ← `log_init()` 一条「播放层 S3 未落地」如实诊断（**不伪造播放事件**）。
风险如实：`__android_log_write` 链接需 liblog；若报 undefined symbol，
单列一轮查 `-llog`，不同时改两处。

## 5. 打包形态（v3.1 已闭环，v6 只换 ELF）

`useLegacyPackaging = true` 由 AGP 注入 merged manifest `extractNativeLibs=true`、
zip entry `Defl:N`；v6 的 `pack-cgo-elf.sh` **只写 ELF 文件**，
不碰 `AndroidManifest.xml` / `build.gradle.kts` / `go-apk.yml`。
CI `go-apk-v6.yml` 跨 run 用 `download-artifact@v4` 拉 v5 的 cgo ELF，
避免把 12 MB ELF 提交进 git；需 `actions:read`（下载失败如实报，不伪造）。

## 6. 剩余 [U]（真机开窗验收才消）

| [U] | 证据 |
|---|---|
| `StdCommandRunner` 真机首次走通 | App 内 7 源 `ok:true` + logcat `FeiyuCore` 的 `call command=... source=...` |
| 三 tag 实际有输出（G5-6） | `adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d` 三 tag 各 ≥1 行 |
| 四证 + 16KB 打包侧复跑 | `verify-v6-apk.sh` 输出；`CGO_ELF_IN_APK=PASS` |
| 开窗回归 2 条 | 切应用返回、旋转/字体缩放重建（v4 已过，只回归不重造） |
| 播放层 4 条 | 熄屏 ≥600000ms 不断音 / 通知锁屏控件 / 省电杀前台服务 / 通知点击恢复 → **S3 才做，仍 N/A** |

## 7. 门禁口径

`bash scripts/gate-go-v6.sh > gate-g10.json` → **7 pass / 0 fail / 4 info**（11 项）。
G9/G8/G7 与 Android 树 `gate.sh G0 G1 G4 G5`、`CONTRACTS_OK: 6` 不回归。
**本包不新增错误码、不改契约真相与生成物**；v6 真机若出现新错误码，
单列一轮按 INV-08 + 字典 §3 处理。`info` 不算 pass。
