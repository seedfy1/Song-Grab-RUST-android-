# ADR-0004 独立进程 `:playback` 放 P1 而非 P0

- status: accepted · date: 2026-12-31
- 关联：`INV-02`、`F-26`(wry #1901)、`F-27`(#16855)、S5

## Context
wry 的 `RustWebViewClient` 未实现 `onRenderProcessGone`，渲染进程被杀会连带 Media3 前台服务；独立进程是根本缓解。但跨进程队列/状态同步正是最难调试处。

## Decision
P0 用**同进程** `MediaSessionService` 跑通主链，让第一批工单只带单一变量；P1 的 S5 再切 `android:process=":playback"` + `onRenderProcessGone` 兜底，并把 `trace_id` 经 Binder/Intent 显式传播。

## Consequences
- 好：P0 现象能干净归因；避免提前付无人可调试的跨进程成本。
- 坏：P0 阶段仍暴露 wry #1901 风险，需写进 G3 真机验收的已知项。

## Confirmation
S5 工单：手动 `kill -9 sandboxed_process` 后播放不中断、无 Activity 冷进程重启时 runtime 能恢复（tao 0.38 `ActivityRequested`）；G5-2 抽样校验跨进程 `trace_id`。
