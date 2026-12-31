# FEIYU_CORE_NETWORK_FAILED

1. **Metadata**：severity=warn / 层=L2/l4 / `C-05`、`C-06` / 步骤 S2
2. **Summary**：端点连通或解析失败（TLS 根集 / 权限 / 白名单 / 响应格式）。
3. **Impact**：该端点不可用；其它端点不受影响。
4. **Prerequisites**：`aapt2 dump permissions`、`network_security_config.xml`、`FeiyuCore:*` logcat。
5. **Triage**：按序查 ① `INTERNET` 是否在合并 manifest ② rustls 内嵌根集是否生效 ③ 域名白名单 ④ 是否明文 HTTP 被 API 28+ 默认禁用 ⑤ 响应 DTO 解析（`core.resolve.failed`）。
6. **Mitigation**：HTTPS 优先；如需 HTTP，走 `http_cleartext_whitelist` flag 且由配置 UI 同步白名单（口径 ④B）。
7. **Verification**：G2 全过；无明文请求；连通自检返回真实结果。
8. **Rollback**：关 flag 回到 HTTPS-only。
9. **Escalation**：伴随 `openssl-sys` 报错 → TLS 口径回退，转 `FEIYU_TOOLCHAIN_NDK_AR_MISSING` 相关检查。
10. **Related**：`DR-03`、`ADR-0006`、`docs/dependency-policy.md`。
11. **Changelog**：S0 登记；状态 ⏳ 待 S2 真机。

## Detect 类行动项
S2 埋 `net.tls` / `net.failure` 且强制 `tls_root=embedded`、`cleartext=false` 字段；G2 加权限与明文检查。
