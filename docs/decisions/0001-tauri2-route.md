# ADR-0001 采用 Tauri 2 移动路线

- status: accepted · date: 2026-12-31
- 关联：v1 辩论裁决、v3 路线、`F-25`(Bili Music 同构案例)

## Context
桌面端为 Tauri 2 + JS 前端 + Rust 进程内 core；需在不丢弃前端与 39 项等价性资产的前提下覆盖 Android。

## Decision
**保持 Tauri 2，同一工程出 Android**：系统 WebView 承载同一份前端，Kotlin 插件承载平台能力，Rust core 编译为 `cdylib` 经 JNI 接入。不采用 Compose 重写、不叠加 Capacitor shell、不迁 Flutter/RN。

## Consequences
- 好：前端与 Rust core 复用率最高；`l5` 白名单、`nativeAudio.ts` 遥控器可平移；社区 AniNest / Oryn / Bili Music 验证过同构分层。
- 坏：吃 WebView 版本碎片与 Tauri Mobile 的 Activity/renderer 生命周期问题，真机+模拟器回归必须写进发布门禁。

## Confirmation
`docs/version-pins.md` 记录实际 Tauri 版本；S1 最小壳能装；G3 真机矩阵覆盖老 WebView 基线（Chrome 67/69）。
