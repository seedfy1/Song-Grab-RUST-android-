# L0–L6 分层契约矩阵（Δ-14 / v4 第 3 节终稿骨架）

> 用法：工单写"轮次 / 层 / 不变量 / 契约 / 门禁"，例如
> `P0-02 / 层 L2(l4) / INV-10 / C-05 / G2+G5-2 / Δ-07`。
> `[U]` = 需要你给一句职责描述后定稿；不影响 S0 其余 11 项。

| 层 | 职责 | Android 处置 | 契约出口 | 守卫门禁 | 步骤 |
|---|---|---|---|---|---|
| L0 入口/运行形态 | `[U]` | `mobile_entry_point` + 现有 `cdylib`；进程内 crate 与 JNI 天然契合，无 subprocess / 无 exe | `lib.rs` / `mobile_entry_point` | G0、G1 | S1 |
| L1 领域核心 | `[U]` | `music-dl-sidecar-rs` **不拆 crate**；`#[cfg(target_os="android")]` 门 + DTO + 依赖黑名单；无状态或持久化 | `resolve(url)->Result<Track,Error>`、`get_playback_url(id)` | G0/G1、等价性 39 | S0/S2 |
| L2 网络 | `[U]` | rustls 编译期内嵌根集；`network_security_config.xml`；端点配置/导入；失败如实 `generic/3` | HTTPS/白名单域名 + `INTERNET` | G2 | S2 |
| L3 平台适配 | `[U]` | JNI 薄适配：`extern "C"` + 错误码 + `catch_unwind`；阻塞任务独立线程；禁 `unwrap` 进热路径 | 稳定 C ABI / DTO | G1、G5-1 | S2/S3 |
| **l4/** `fallback`/`grab`/`ports` | 端点链与回退 | L2 的具体实现落点；`cargo-ndk` 的 `CC_*`/`AR_*` 接 NDK clang | `endpoints` 配置 DTO | G0/G2 | **S2（v3 未点名，此处补）** |
| **l5/** `commands`/`desktop_commands`/`music_commands` | 命令白名单 dispatch | **最大既有资产，完整复用**；新增 `playback_*` 双白名单、逻辑一份；`android.rs` 转 `commands::dispatch` | `contracts/generated/command_whitelist.json` | G1/C-01 | S2/S3/S8 |
| **l6** `l6_shortcuts.rs` | 桌面全局快捷键 | `#[cfg(not(mobile))]` 隔离 + 能力位隐藏；**不删代码**（desktop-only by design） | `platform.ts` 能力位 | 等价性 39 / 架构 14 | S8 |
| 前端适配层 | UI / 交互 | `platform.ts` 能力位 + **`nativeAudio.ts` 唯一遥控器**；只发意图 / 订阅快照 | `bindings/feiyu.ts`（ts-rs 正式接入后由 derive 覆盖） | G1/G5-1 | S3/S7 |
| Kotlin 平台层 | 播放 / 生命周期 | 自研 `PlaybackService.kt`、`FeiyuPlugin.kt`、`MainActivity.kt`；P1 起 `:playback` 独立进程 | Binder/Intent + MediaItem/URI | G3 全组 | S3/S5/S6 |
| 门禁层 | 契约验证 | 39 等价性 + 14 架构 + 19 编译期，桌面常驻；Android 每轮 `cargo check` | `gate.sh` JSON 摘要 | 全轮次 | 全部 |

## 不变量 / 契约索引
- **INV-01** Media3 是播放状态唯一权威源 · **INV-02** 播放进程不加载 Rust 解析 · **INV-03** 前端唯一遥控器 · **INV-04** 命令双白名单 · **INV-05** panic 不过 JNI · **INV-06** cfg 隔离而非删除 · **INV-07** gen/android 入库且 init 仅一次 · **INV-08** 每轮一个变量 · **INV-09** 发布四证 · **INV-10** 端点为空如实报错
- **C-01** JS→Tauri · **C-02** Tauri→Rust core · **C-03** Rust→JNI · **C-04** Kotlin→播放服务 · **C-05** 网络层 · **C-06** 授权两层核对 · **C-07** 构建

## 归因树（按 logcat tag 分派）
`FeiyuCore` → L1/L2/l4 · `FeiyuBridge` → L3/JNI · `FeiyuPlayback` → Kotlin 播放层 · `FeiyuCmd` → l5 · `FeiyuShell` → Activity/WebView · `FeiyuUI` → 前端遥控器。
