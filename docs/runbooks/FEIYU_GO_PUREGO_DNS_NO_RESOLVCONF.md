# FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF

> S2-GO/v5 runbook（11 段 + Detect 类）。错误码已按 `docs/error-codes.md` §3 流程登记：
> `contracts/feiyu.toml` → `gen-contracts.sh`（6 份产物）→ 本 runbook → G5-5。
> 事实源：`window-acceptance.md` 7 源表 + `工单-S2-GO-v4-执行端回交.md` §7.4/§9。

1. **Metadata**：severity=error / 层=L1 / S2-GO/v5 / INV-08,INV-10 / ADR-0008,ADR-0009 / G9-2,G9-3
2. **Summary**：`CGO_ENABLED=0` 编出的纯 Go ELF 在 Android 上用 Go 自带 DNS 解析器，
   但 Android **没有 `/etc/resolv.conf`**（`ls -l /etc/resolv.conf` → No such file），
   解析器回落到 `[::1]:53` → `read udp ...: connection refused`。
   `run-as com.songgrab.app` 用 app uid 跑结果相同，排除权限因素。
   与网络权限无关（`aapt2 dump permissions` 已含 `INTERNET`），也未到达 HTTP 层。
3. **Impact**：Go ELF 路径下 7 源全部 `lookup ... on [::1]:53: connection refused`，
   耗时 81–387ms、条数 0、业务码 generic（酷我 `restricted(exit 5)`）。
   当前生产装配仍是 `InProcessRunner`（Rust 进程内，bionic/libc 解析），
   所以 App 内「试搜」有结果 —— **不要把 UI 有结果误判为 Go ELF 可用**。
4. **Prerequisites**：v4 接线已落地（commit `4ad8c7b71e4b`）、
   v3.1 `useLegacyPackaging=true`、真机 execve 已 PASS、adb 无线调试通道可用、
   Go 1.25.1 + NDK r28c（`28.2.13676358`）在 CI x86_64 runner 或设备侧可得。
5. **Triage（按顺序取证）**：
   - `adb shell ls -l /etc/resolv.conf` → No such file（纯 Go 解析器无配置源）
   - `adb shell getprop net.dns1` / `net.dns2` → Android 实际 DNS 走 netd，不写 resolv.conf
   - `adb shell $NATIVE_LIB_DIR/libmusic-dl-sidecar.so search --source bilibili --keyword hello --limit 3`
     → 看是否 `lookup ... on [::1]:53`
   - `readelf -d libmusic-dl-sidecar.so | grep NEEDED` → v2 纯 Go 版 `NEEDED=0`；
     cgo 版应有 bionic 的 `libc.so` / `libdl.so`
   - `go version -m <elf> | grep CGO_ENABLED` → 当前为 0
6. **Mitigation（v5 唯一变量）**：
   **`CGO_ENABLED=1` + NDK clang 交叉重编**，让 Go 的 `net` 走 cgo 的
   `getaddrinfo`（bionic / netd），从而拿到 Android 的真实 DNS。
   脚本 `scripts/build-go-android-cgo.sh`、CI `.github/workflows/go-cgo-rebuild.yml` 已给。
   `CC=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang`、
   `GOOS=android GOARCH=arm64`、`GOPROXY=off` 本地 replace 不变。
   **备选（不混进 v5）**：Go 侧用 `net.DefaultResolver` 配自定义 Dial 读 `net.dns1`，
   属改上游 Go 源码，单列一轮。
7. **Verification**：真机
   `$NATIVE_LIB_DIR/libmusic-dl-sidecar.so search --source bilibili --keyword hello --limit 3`
   返回 `ok:true` 且条数 >0；7 源表补齐 HTTP 状态 / 业务 code / 条数 / 耗时；
   `readelf -d` 见 bionic NEEDED；`go version -m` 见 `CGO_ENABLED=1`。
   **注意**：这只验 ELF 自身能联网，不等于生产路径已切到 Go（那是 v6）。
8. **Rollback**：保留 v2 纯 Go ELF 作对照产物，不覆盖 `lib/arm64-v8a/libmusic-dl-sidecar.so`
   直到 cgo 版真机 7 源判据通过；`nativeAudio.ts` 唯一遥控器保证回退不波及前端。
9. **Escalation**：cgo 版仍 DNS 失败 → 单列一轮查
   `GODEBUG=netdns=cgo+2` 的实际解析器选择、Android 17 对 `getaddrinfo` 的限制、
   `LOCAL_NETWORK` 权限与 netd 策略；不靠猜改业务代码。
10. **Related**：`FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED.md`（路径接线，不同层）、
    `FEIYU_GO_WX_EXEC_BLOCKED.md`（形态）、`docs/decisions/ADR-0009.md`、
    `scripts/build-go-android-cgo.sh`、`scripts/gate-go-v5.sh`（G9）、
    `docs/version-pins-go-v5.md`、`scripts/collect-v4-evidence.sh`。
11. **Changelog**：S2-GO/v5 登记；状态 ⚠️ 待 cgo 版真机 7 源 `ok:true` 证据，拿到后更新。

## Detect 类行动项
G9-2 把「runbook 已登记且 `gen-contracts` 生成物无漂移」变成机器检查（G5-5 复核）；
G9-3 把「cgo 重编脚本 + CI 接线存在且 `bash -n` 过」变成形态守卫；
G9-7 固定标 `info`：`seven_source_replay` 只能真机给证据，防止把脚本当交付；
`collect-v4-evidence.sh` 的 `EXECVE_REALITY` 判据已由「`--help` 退 0」改为
「`sources` 退 0 且输出 `"ok":true`」，消除 v4 的误报 FAIL。
