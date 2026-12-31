# ADR-0005 版本由代码倒推、targetSdk 压 36

- status: accepted · date: 2026-12-31
- 关联：`DR-01` / `DR-02`、`F-05`(Play API 36)、`F-22`

## Context
外部报告钉的 `tauri 2.12.7` 与本仓 `Cargo.lock` 的 **2.13.1** 不一致；Tauri 2.12 模板又已把 `targetSdk` 提到 37（Android 17），而 Play 硬要求是 2026-08-31 起 API 36+。

## Decision
- **DR-01**：版本表由 `cargo tree -i tauri` 与 CLI 模板实际钉值倒推，禁止手写臆测；`docs/version-pins.md` 为唯一事实源。
- **DR-02**：首版 `minSdk 24 / targetSdk 36 / compileSdk 36`；若模板强制 37，S1 覆盖回 36 并单列 Android 17 权限差异工单。
- `RUSTFLAGS` 只走环境变量（写 `.cargo/config.toml` 会被 Tauri CLI 覆盖静默失效）。

## Consequences
- 好：`build_id` 的 `version_pins_hash` 可复现；避免版本漂移造成"哪套环境"的额外工单轮次。
- 坏：模板升级时要重新 diff 版本表。

## Confirmation
S0 出口版本表无 `[U]` 残留；`scripts/inject-build-id.sh` 用的 hash 来自同一文件。
