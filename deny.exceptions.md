# 供应链例外登记（Δ-10 / G0）

规则：**"工具跑过"不等于"依赖安全"**。任何 ignore / 临时豁免都必须登记以下字段，且到期复核。

| 字段 | 说明 |
|---|---|
| owner | 责任人 |
| rationale | 为什么可接受（如"不可达路径"） |
| profile | 影响的构建 profile / target |
| compensating_control | 补偿控制 |
| expiry | 到期日（ISO-8601），到期未复核即视为失效 |

## 当前登记

| id | owner | rationale | profile | compensating_control | expiry |
|---|---|---|---|---|---|
| （空） | — | — | — | — | — |

## 待 S11 终检核对的分发义务
- 本仓 `LICENSE-UPSTREAM-AGPL-3.0.txt` / `LICENSE-UPSTREAM-MIT.txt` 与 `music-dl-sidecar-rs` 的 `MIT OR AGPL-3.0-only` 双许可 → 明确**走 MIT 路径分发**
- Rust 依赖树里的 GPL/AGPL/LGPL 组件逐项核对（cargo-deny 的 licenses 结果 + CycloneDX SBOM 交叉验证）
- `THIRD_PARTY_NOTICES` 随 Release 归档，与 SBOM 一致才算 G4 通过
