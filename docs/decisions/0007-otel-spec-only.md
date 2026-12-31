# ADR-0007 只借 W3C TraceContext 规范，不引入完整 OTel SDK

- status: accepted · date: 2026-12-31
- 关联：`D-02`、`E-01`、`INV-05`、`R-01`

## Context
可诊断性方案需要 `trace_id` 跨 JS → Tauri → Rust → JNI → Kotlin → `:playback` 传播；OTel SDK/Collector 是最完整实现，但会扩大依赖面并重新触发 C 依赖风险（R-01）。

## Decision
只借规范：16 字节 `TraceId` / 8 字节 `SpanId`、`traceparent` 格式、日志注入 `TraceId`/`SpanId`、时间/执行上下文/来源三维关联；本地用 `tracing` span + 显式 extras 实现，**不引 OTel SDK / Collector**。需要跨设备上报时再评估。

## Consequences
- 好：纯 Rust 依赖面；`tracing`/`tracing-error` 已足够覆盖异步与跨进程逻辑调用树。
- 坏：没有后端可视化追踪系统；靠 `diag-bundle.sh` + `trace_id` 过滤做人工归因。

## Confirmation
G5-2 抽样 `trace_id` 能串起 ≥4 层；`docs/event-schema.md` 的字段表与传播链为实现契约。
