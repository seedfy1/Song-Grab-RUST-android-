# 错误码字典 v1（Δ-05 / G5-5）

> 单一事实源：`contracts/feiyu.toml` 的 `[[errors]]`；生成表见 `contracts/generated/error_codes.md`。
> 规则：字典里每个 code 必须有 `docs/runbooks/<code>.md`；每条 runbook 的 postmortem 行动项必须含 **Detect 类**（回写埋点 / G5 检查项 / 新错误码）。
> 排查顺序固定：① 最后一条 `error_code` → ② 字典查层与 runbook → ③ `trace_id` 拉全链路 → ④ 最短复现 → ⑤ `git bisect run scripts/gate.sh G1`。

## 1. 分层错误契约
底层（L1/L3）`thiserror` 强类型枚举带精确参数；顶层（JNI/Kotlin 桥）`anyhow::Context` 因果链；对外统一错误码 + 用户可见文案，**不把 Rust 调试文本直接给用户**。`tracing-error` 的 `ErrorLayer` 捕 `SpanTrace`，补异步/跨进程物理栈断裂处的逻辑调用树。

## 2. 字典

| code | 层 | 严重度 | 用户可见文案 | runbook |
|---|---|---|---|---|
| FEIYU_CORE_ENDPOINT_EMPTY | l4 | warn | 请先配置音源端点；未配置时如实失败，不伪造数据（generic/3 口径） | `docs/runbooks/FEIYU_CORE_ENDPOINT_EMPTY.md` |
| FEIYU_CORE_NETWORK_FAILED | L2 | warn | 网络或音源不可用，请查看连通自检结果 | `docs/runbooks/FEIYU_CORE_NETWORK_FAILED.md` |
| FEIYU_TOOLCHAIN_NDK_AR_MISSING | G0 | error | 构建环境问题，请检查 NDK_HOME 与 CC_*/AR_* 接线 | `docs/runbooks/FEIYU_TOOLCHAIN_NDK_AR_MISSING.md` |
| FEIYU_JNI_PANIC_GUARD | L3 | error | 内部错误，已生成诊断包 | `docs/runbooks/FEIYU_JNI_PANIC_GUARD.md` |
| FEIYU_PLAYBACK_FGS_TIMEOUT | Kotlin | warn | 播放被系统中断，可从通知恢复 | `docs/runbooks/FEIYU_PLAYBACK_FGS_TIMEOUT.md` |
| FEIYU_CMD_NOT_IN_WHITELIST | l5 | error | 内部契约错误，已生成诊断包 | `docs/runbooks/FEIYU_CMD_NOT_IN_WHITELIST.md` |
| FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED | L1 | error | 多源能力暂不可用，已生成诊断包 | `docs/runbooks/FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED.md` |
| FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF | L1 | error | 网络解析不可用，请检查构建口径（cgo/bionic） | `docs/runbooks/FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF.md` |

## 3. 与既有口径的关系
- `generic/3`（端点未配置 / 网络失败的如实口径）**保留并纳入字典**，归 `FEIYU_CORE_ENDPOINT_EMPTY` 与 `FEIYU_CORE_NETWORK_FAILED`（INV-10：不伪造数据）。
- 新增错误码必须先改 `contracts/feiyu.toml` → 跑 `gen-contracts.sh` → 补 runbook → G5-5 才过。
- `FEIYU_TOOLCHAIN_NDK_AR_MISSING` 来自 S0 G0 探针实证（见 `编译环境_分工契约.md` 第 9 节），是首个由真实失败沉淀的字典项。

## 4. 门禁
G5-5 检查字典无孤儿码、runbook 存在、ADR 可追溯；G1 检查生成表与字典一致（CONTRACT_DRIFT 失败即停）。
