# ADR-0003 自研 Kotlin 播放层（①A→C 翻转）

- status: accepted（supersedes v2 的插件 vendor 版）· date: 2026-12-31
- 关联：v2 五条重裁、v3 裁决、`INV-01`

## Context
v2 因"会 Rust 的只有 AI、无 Kotlin 调试闭环"撤销自研，改用现成插件。随后用户确认 **有编译环境、能真机实测、以工单往返**——闭环补齐，撤销理由消失。

## Decision
恢复自研 Kotlin 为主交付：`PlaybackService.kt`(`MediaSessionService`→P1 `MediaLibraryService`)、`FeiyuPlugin.kt`、`MainActivity.kt`；不引入 `tauri-plugin-native-audio`。交互按 v3 工单协议，每轮一个变量。

## Consequences
- 好：兑现独立进程规避 wry #1901、`MediaLibraryService` 自管前台态、原生队列/Auto/焦点策略、供应链只锁官方、与 `l5` 白名单精确对齐。
- 坏：依赖真机工单往返收敛；`nativeAudio.ts` 遥控器必须作为"引擎可替换"的回退缝保留。

## Confirmation
S3 熄屏 ≥600000 ms + 控件 + 切应用不断音；P0 三轮不通即按 v4 第 9 节回退到插件 vendor 版或前台试听版。
