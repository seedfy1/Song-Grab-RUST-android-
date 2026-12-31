# E-01 事件 Schema（Δ-02）

> 单一事实源：`contracts/feiyu.toml` 的 `[[events]]`；生成物 `contracts/generated/event_names.txt` 由 `gen-contracts.sh` 派生，G5-1 校验覆盖。

## 1. 固定字段（每条事件）

```json
{
  "ts": "ISO-8601 UTC",
  "level": "debug|info|warn|error",
  "event": "稳定事件名",
  "trace_id": "16-byte hex",
  "span_id": "8-byte hex",
  "parent_span_id": "8-byte hex | null",
  "layer": "L0|L1|L2|L3|l4|l5|l6|UI|Kotlin|Shell",
  "inv": "INV-0x | null",
  "contract": "C-0x | null",
  "tag": "FeiyuCore|FeiyuBridge|FeiyuPlayback|FeiyuCmd|FeiyuShell|FeiyuUI",
  "build_id": "<commit>-<version_pins_hash>-<abi>",
  "commit": "git sha",
  "abi": "arm64-v8a|x86_64",
  "device": "model / android_api / webview_ver",
  "duration_ms": 0,
  "error_code": "字典编码 | null",
  "error_cause": "因果链文本 | null",
  "endpoint_hash": "sha256 前 12 位 | null",
  "process": "main|:playback"
}
```

## 2. 事件名空间（稳定、可枚举）
`intent.*` / `cmd.*` / `core.*` / `net.*` / `jni.*` / `plugin.*` / `svc.*` / `fgs.*` / `focus.*` / `media.*` / `ipc.*` / `activity.*` / `webview.*` / `gate.*`。
S0 已登记 8 个（见 `event_names.txt`）；S1~S6 按分层埋点矩阵补齐，覆盖度由 G5-1 判。

## 3. 级别规范（D-05）
`ERROR` 不可恢复且用户明显受损；`WARN` 异常但可恢复；`INFO` 组件负责的系统级状态（不重复记录）；`DEBUG` 通向异常的状态变化；`TRACE` 开发者信息与栈。
日志一律单行、`Statement: param1=v1` 格式；WARN/ERROR 以 `Failed to ...` / `Cannot ...` 开头；**只在异常被处理处记录**，栈只进 TRACE/DEBUG。

## 4. 关联传播链（D-02）
```
nativeAudio.ts 生成 trace_id
 → invoke payload [C-01] → l5 cmd.dispatch [INV-04]
 → Rust tracing span（core/net）[C-02]
 → JNI 导出函数参数 [C-03]
 → Kotlin 插件起新 span_id
 → Binder/Intent extras 带 trace_id 到 :playback（process=:playback）
```
只借 W3C TraceContext 规范（16B TraceId / 8B SpanId / `traceparent` 格式），**不引入完整 OTel SDK**（ADR-0007）。

## 5. 分层埋点矩阵（摘要）

| 层/边界 | 必埋事件 | tag |
|---|---|---|
| `nativeAudio.ts` | `intent.play` / `state.snapshot` | FeiyuUI |
| `l5` 白名单 | `cmd.dispatch` / `cmd.denied` | FeiyuCmd |
| L1 core | `core.resolve.start/succeed/fail` | FeiyuCore |
| L2/l4 | `net.endpoint.load` / `net.failure` | FeiyuCore |
| L3 JNI | `jni.enter/exit` / `jni.panic_guard` | FeiyuBridge |
| Kotlin 插件/服务 | `plugin.cmd` / `svc.*` / `fgs.state` / `focus.change` / `media.button` | FeiyuPlayback |
| `:playback` | `ipc.*` / `ipc.trace.propagate` | FeiyuPlayback |
| Activity/WebView | `activity.*` / `webview.renderer_gone` | FeiyuShell |

## 6. 采集与脱敏（D-04 / G5-4）
```
adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:*
adb logcat -b main -b system -b crash -d
adb bugreport
```
`diag-bundle.sh` 出门前二次脱敏；release 关闭 tracing 与 Webview 日志目标；URL/cookie/token 一律哈希化或 `<redacted>`。
