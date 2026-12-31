# FEIYU_CORE_ENDPOINT_EMPTY

1. **Metadata**：severity=warn / 层=l4 / `INV-10`、`C-05` / 步骤 S2
2. **Summary**：`endpoints.json` 为空或用户未配置，解析请求如实失败（`generic/3` 口径）。
3. **Impact**：搜不到 / 播不了，但**不得伪造数据**；用户需自行配置端点。
4. **Prerequisites**：端点配置 UI（S2）、连通自检入口、`diag_bundle`。
5. **Triage**：看 `net.endpoint.load` 事件与最后 `error_code`；`FeiyuCore:*` logcat；确认 `endpoint_hash` 为 null。
6. **Mitigation**：走端点配置/导入；配置 UI 明确提示"工具软件、不内置端点"。
7. **Verification**：配置 HTTPS 端点后 `endpoint_check` 返回真实结果；清空后仍如实失败。
8. **Rollback**：端点为运行期配置，关 `http_cleartext_whitelist` flag 不影响本码。
9. **Escalation**：配置后仍失败 → 转 `FEIYU_CORE_NETWORK_FAILED`。
10. **Related**：`C-05`、`docs/error-codes.md`、合规声明（不内置端点）。
11. **Changelog**：S0 登记；`generic/3` 既有口径纳入字典。状态 ✅（S2 真机验收待跑）。

## Detect 类行动项
S2 埋 `net.endpoint.load` 与 `net.failure`；G2 加"空端点必须如实失败"检查；Δ-08 产一条回放 fixture。
