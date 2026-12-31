# FEIYU_JNI_PANIC_GUARD

1. **Metadata**：severity=error / 层=L3 / `INV-05`、`C-03` / 步骤 S3
2. **Summary**：JNI 边界捕获到 unwind 型 panic，已转错误码而非让进程崩。
3. **Impact**：当次调用失败；`catch_unwind` 不覆盖 `panic=abort` 型，`extern "C"` 的兜底是 abort。
4. **Prerequisites**：`FeiyuBridge:*` logcat、`set_hook` 落盘的 backtrace、`artifacts/<build_id>/` 符号。
5. **Triage**：`jni.enter/exit` 配对、`jni.panic_guard` 事件；`ndk-stack -sym <unstripped .so> -dump crash.log` 还原 `<file>:<line>`。
6. **Mitigation**：把该输入路径的 `unwrap/expect` 改为 `Result` + 错误码（`clippy` 已有 `unwrap_used/expect_used=deny`）；大对象改序列化/流式。
7. **Verification**：同一 `trace_id` 的回放 fixture 进 G1（Δ-08）；真机不再出现该栈。
8. **Rollback**：关对应 feature flag；不改 ABI 形态。
9. **Escalation**：出现 abort 型崩溃且无栈 → 检查符号归档（G5-3）。
10. **Related**：`ADR-0007`（不引 SDK）、`docs/event-schema.md`。
11. **Changelog**：S0 登记；状态 ⏳ 待 S3。

## Detect 类行动项
S3 埋 `jni.panic_guard`（带 `catch_unwind` 结果）；G5-3 校验符号归档；新增 fixture 由 postmortem 强制产出。
