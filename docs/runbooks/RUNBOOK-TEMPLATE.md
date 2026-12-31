# RUNBOOK TEMPLATE（Δ-05，11 段结构，来自开源 Runbook Hub）

> 文件名：`docs/runbooks/<ERROR_CODE>.md`。成功的方案与**失败探索**同等记录（弯路是下次最省时间的起点）。

## 1. Metadata
service / owner / severity / last_updated / 关联 `error_code` / 关联 `INV` / `C` / `ADR`

## 2. Summary
一句话：什么环境 + 什么问题。

## 3. Impact
什么会坏；影响范围与持续时长；用户可见表现。

## 4. Prerequisites
工具 / 权限 / 环境 / `build_id` 区间 / `diag_bundle` 位置。

## 5. Triage & Diagnosis
固定顺序：① 最后一条 `error_code` ② `trace_id` 拉全链路 ③ `gate.sh` 摘要看哪级失败 ④ logcat tag 分派层 ⑤ 符号化（`ndk-stack -sym`）⑥ 最短复现。

## 6. Mitigation Steps
可复制命令；每步标注"是否改变当前工单的唯一变量"。

## 7. Verification
怎么确认修好：门禁项 + 真机打勾项 + `diag_bundle` 复采。

## 8. Rollback
关哪个 feature flag（Δ-12）/ 回退到哪个插件 vendor 版本；如何确认回滚生效。

## 9. Escalation
何时升级、找谁、需要什么证据。

## 10. Related Runbooks
关联错误码、同类 postmortem、相关 ADR。

## 11. Changelog
逐字保留原始报错、关键命令、排除掉的方案与排除原因；状态 ✅ 已解决 / ❌ 未解决（未解决也要写"若再尝试的切入建议"）。

---

## 附：postmortem 行动项分类（Google SRE）
Investigate / Mitigate / Repair / **Detect** / Prevent —— **Detect 类强制回写**：新增埋点事件、新增 G5 检查项、或新增 `error_code` + fixture。Δ-08 把修过的问题转成 `tests/fixtures/<error_code>/` 回放语料，G1 永久拦截。
