# FEIYU_CMD_NOT_IN_WHITELIST

1. **Metadata**：severity=error / 层=l5 / `INV-04`、`C-01` / 步骤 S2、S8
2. **Summary**：命令未登记双白名单，dispatch 拒绝调用。
3. **Impact**：该能力在 Android 上不可达；通常是"改了代码没改契约"或反之。
4. **Prerequisites**：`contracts/generated/command_whitelist.json`、`cmd.dispatch` / `cmd.denied` 事件。
5. **Triage**：`bash scripts/gen-contracts.sh --check`（CONTRACT_DRIFT）；`gate.sh G1` 的 `contract_drift` 项；对照 `l5/commands.rs` 与 `android.rs`。
6. **Mitigation**：**只改 `contracts/feiyu.toml` 一处** → 跑 `gen-contracts.sh` → S2/S8 把生成白名单接入 dispatch；禁止手工抄第二份（Δ-06）。
7. **Verification**：G1 生成物无漂移；capabilities 与白名单逐项对齐（C-06）；桌面 39/0 + 14/14 + 19/19 全绿。
8. **Rollback**：回到上一版 contracts 生成物；feature flag 不动。
9. **Escalation**：若 desktop 与 android 白名单语义不一致 → 升到 ADR 层复审。
10. **Related**：`ADR-0002`、`docs/layer-map.md`、`contracts/README.md`。
11. **Changelog**：S0 登记；状态 ⏳ 待 S2 接入。

## Detect 类行动项
S2 埋 `cmd.denied`（带 `whitelist_hit`）；G1 的 `git diff --exit-code -- contracts/generated` 常驻。
