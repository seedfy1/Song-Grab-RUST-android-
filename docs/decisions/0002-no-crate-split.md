# ADR-0002 Rust core 不拆 crate，用 cfg 门 + DTO

- status: accepted · date: 2026-12-31
- 关联：v1 裁决、v2/v3 维持、`INV-02`、`C-02`

## Context
官方规范报告曾建议拆三份 crate（domain / platform / adapter）以清晰边界；但拆分会动到刚清理完、39 项断言全绿的桌面代码，且当前只有一套能跑门禁的环境。

## Decision
`music-dl-sidecar-rs` **物理不拆**：`#[cfg(target_os="android")]` 门 + DTO 化 + 依赖黑名单实现平台隔离；物理拆分后移到真机版本稳定之后。播放进程不加载、不调用 Rust 解析（INV-02），只经 MediaItem/URI 传递结果。

## Consequences
- 好：桌面 39/0 + 14/14 + 19/19 门禁不回归；改动面最小；避免双份 Rust 状态。
- 坏：cfg 门会让单文件条件编译变多，需 `cargo check --target aarch64-linux-android` 常驻护航。

## Confirmation
G0 每轮跑 Android target check；G1 常驻桌面门禁；新增 `#[cfg]` 必须同步 `docs/layer-map.md`。
