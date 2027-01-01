# S2-GO/v5 收口说明（四件套 · 唯一变量 = Go ELF 的 Android DNS 口径）

> 覆盖目标：**Android 侧树根** `/root/w/gh`。
> `unzip -q feiyu-android-S2-GO-v5.zip -d <Android 侧树根>/`；内容直接在包根，无顶层前缀。
> 另有 `patches/go-base/` 两件属 **Go 独立根** 可选补丁，搬运指令见 §三，**不并入 Android 树覆盖**。
>
> 本轮**不改业务代码、不动 v4 接线、不动 go-apk.yml 调用、不切 runner**。

## 一、变更文件清单

**Android 侧树（覆盖 8 / 新增 4）**

| 文件 | 类别 | 说明 |
|---|---|---|
| `contracts/feiyu.toml` | 覆盖 | +2 错误码（字典 §3 单一事实源） |
| `contracts/generated/error_codes.md` | 覆盖 | gen-contracts 重生成 |
| `contracts/generated/contracts.snap` | 覆盖 | 同上 |
| `contracts/generated/capabilities.android.json` | 覆盖 | 同上 |
| `contracts/generated/command_whitelist.json` | 覆盖 | 同上 |
| `contracts/generated/event_names.txt` | 覆盖 | 同上 |
| `contracts/generated/bindings/feiyu.ts` | 覆盖 | 同上（内容不变，随生成流程重出） |
| `docs/error-codes.md` | 覆盖 | 字典 +2 行 |
| `scripts/collect-v4-evidence.sh` | 覆盖 | **修 v4 误报判据**（§二） |
| `docs/runbooks/FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF.md` | 新增 | 11 段 + Detect |
| `scripts/gate-go-v5.sh` | 新增 | 独立 G9（6 pass / 0 fail / 3 info） |
| `docs/version-pins-go-v5.md` | 新增 | v4 基线 + execve 证据固化 + DNS 根因 + 剩余 [U] |
| `S2-GO-V5-DELIVERY.md` | 新增 | 本文件 |

**`patches/go-base/`（Go 独立根可选，不自动覆盖）**
- `scripts/build-go-android-cgo.sh`：`CGO_ENABLED=1` + NDK clang 重编
- `.github/workflows/go-cgo-rebuild.yml`：CI 编出 cgo ELF artifact，**不碰 APK**

**未动**：`src-tauri/**`（含 v4 接线）、`scripts/gate.sh`、`scripts/gate-go-v3.sh`、
`scripts/gate-go-v4.sh`、`scripts/pack-go-elf.sh`、`scripts/check_elf_alignment.sh`、
`.github/workflows/go-apk.yml`、`android.yml`、ADR-0008/0009、
既有 version-pins 三份、冻结归档（S2-p1-v1 / S2-p2-p5-v1 / Q 组 22 项 / 四源骨架）、
Go 独立根整棵（除非按 §三搬运补丁）、`EXEC-AGENT-PROMPT-S2.md`（已作废）。

## 二、改动说明 + 归因假设

**v4 回执逐条采纳**：接线 commit `4ad8c7b71e4b`、CI go-apk 53128014646 / android-gate 53128014741 双 success、
G8 7/0/3、gate 16/0/8、四证 ALIGNED、APK 71,056,813 B / sha `ee479c7a…`、
execve 实测 PASS（`ls -l` 755、`/data` 无 noexec、`sources` `ok:true`）、
无线调试通道已解、开窗 2 过 4 N/A、三 tag 0 行。

**三处我认的账**：
1. **`collect-v4-evidence.sh` 判据不适用**：以 `--help` 退 0 判 `EXECVE_REALITY`，
   但 Go CLI 要求 command 第一位，`--help` 被当命令、退 2 却输出真实 JSON 信封
   → v4 误报 FAIL。已改 `sources` 退 0 且输出 `"ok":true`；`--help` 降级为「仅留档」。
2. **v3 的「本树无 contracts/feiyu.toml」错口径**已在 v4 纠正；本包按字典 §3 真正执行闭环，
   不是补文字。
3. v4 工单 §7.5 指出 G5-6 三 tag 不可能满足 —— 属实，**留 v6 埋点**，本包不假造日志。

**归因（v5 唯一变量）**：7 源全挂在 DNS 层，未达 HTTP。
`CGO_ENABLED=0` 的纯 Go 解析器在 Android 找不到 `/etc/resolv.conf`，回落 `[::1]:53`；
`run-as` app uid 同结果，排除权限；`INTERNET` 权限已在 aapt2 输出中，排除权限缺失。
这是 **v2 方案 C 早就登记的「失败再单列一轮上 CGO_ENABLED=1 + NDK clang」分支**，
按 INV-08 正好单列本轮，不回退、不改第二个变量。

**关键边界（别误判）**：生产装配仍是 `InProcessRunner`（`lib.rs:85-91`、
`l5/commands.rs:674-677`），`ensure_program()` 的 nativeLibraryDir 路径被忽略。
→ Go ELF **可 execve、可输出 JSON，但业务没走它**；App 内「试搜」有结果来自 Rust 进程内实现。
切 `StdCommandRunner` + 三 tag 埋点是 **v6**，不混进 v5。

**字典闭环**：`FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED`（v4 路径码）与
`FEIYU_GO_PUREGO_DNS_NO_RESOLVCONF`（v5 DNS 码）一并登记 →
`gen-contracts.sh` 重生成 6 份 → 两份 runbook 齐 → G5-5 复核无孤儿码。
两码同属「失败沉淀」收口动作，不算业务变量扩散。

## 二b、消歧表（两棵树 / 旧件 / 字段）

| 易混点 | 裁定 |
|---|---|
| **两棵树** | Android 侧树（本包覆盖目标，`gen/android` / 出 APK / 开窗）↔ Go 独立根（`/root/w/go-base`，`go-src/` 与产 ELF）。**cgo 重编属 Go 独立根**，故放 `patches/go-base/`，不自动覆盖 |
| 三份门禁 + 新增 | `gate.sh`(G0/G1/G4/G5) / `gate-go-v3.sh`(G7) / `gate-go-v4.sh`(G8) / `gate-go-v5.sh`(G9)，互不覆盖 |
| `EXECVE_REALITY` | v4 真机已 PASS；固化在 `version-pins-go-v5.md` §2，G8 的 info 位有出处但**不改成 pass**（G8 是历史轮次门禁，不回写） |
| 7 源表 | v4 的 7 行是 **纯 Go 版失败事实**，不是 cgo 版结果；cgo 版真机表由本轮验收产生 |
| `EXEC-AGENT-PROMPT-S2.md` | 整体作废，不要复制、不要按它跑 39/0 门禁或五源 provider |
| 工单 `commit` / `run id` | Go 独立根无 `.git`；未 push 写 `N_A` / `无 CI run` |

## 三、你要执行的命令

```bash
# A. 收口包（Android 侧树）
unzip -q feiyu-android-S2-GO-v5.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/gen-contracts.sh --check          # CONTRACTS_OK: 6 in sync
bash scripts/gate-go-v5.sh > gate-g9.json      # 贴摘要，0 fail
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
bash scripts/gate-go-v4.sh > gate-g8.json      # 不回归：7/0/3

# B. cgo 重编（Go 独立根，唯一变量的落地）
cp -a <Android 侧树根>/patches/go-base/. <Go 独立根>/
cd <Go 独立根>
NDK_HOME=/path/to/ndk/28.2.13676358 bash scripts/build-go-android-cgo.sh
# 或 push 跑 patches 里的 go-cgo-rebuild.yml → artifact go-android-cgo-elf

# C. 真机判据（把新 ELF 推到设备，替换 nativeLibraryDir 下的 .so 后）
adb shell $NATIVE_LIB_DIR/libmusic-dl-sidecar.so search --source bilibili --keyword hello --limit 3
bash scripts/collect-v4-evidence.sh <apk> v5-evidence   # 修正后的判据应得 EXECVE_REALITY=PASS
```

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | 无顶层前缀；全 ASCII 名；`patches/go-base/` 不自动覆盖另一棵树 |
| 2 | 契约闭环 | `CONTRACTS_OK: 6`；G5-5 无孤儿码；两 runbook 存在 |
| 3 | G9 | `gate-g9.json` **6 pass / 0 fail / 3 info**；G8 7/0/3、G7 7/0/2 不回归 |
| 4 | 判据修正 | `collect-v4-evidence.sh` 得 `EXECVE_REALITY=PASS`（`sources` 退 0 + `ok:true`），不再误报 |
| 5 | **cgo ELF** | `CGO_BUILD_OK`、`go version -m` 见 `CGO_ENABLED=1`、`readelf -d` 见 bionic NEEDED、LOAD 对齐仍 ≥16KB |
| 6 | **7 源真机** | `bilibili` 返 `ok:true` 且条数 >0；7 源表补齐 HTTP 状态 / 业务 code / 条数 / 耗时 |
| 7 | 单变量 | 未动 v4 接线、业务代码、`go-apk.yml` 调用、runner 装配、冻结归档 |

**如实边界**：产出端无 Go 工具链、无 NDK、无真机、无联网，
**不含 cgo ELF、不含 APK、不宣称 DNS 已通**；G9 三个 `info` 位
（`seven_source_replay` / `runner_switch_deferred` / `window_acceptance_deferred`）
固定留给真机与后续轮次，`info` 不算 pass；`skipped`/`info` 均不计入 pass。

我侧自检：新 `.sh` 与 cgo 脚本 `bash -n` 全过；两个 YAML 解析得单 job；
完整验证树（214 文件业务基线 + S1-v5 增量 + v3/v3.1/v4/v5 覆盖 = 277 文件，
中文名 mojibake 已还原）`gen-contracts.sh --check` 得 `CONTRACTS_OK: 6`、
**G9 6 pass / 0 fail / 3 info**、G7 **7/0/2**、`gate.sh G0 G1 G4 G5` **10 pass / 0 fail / 9 skipped+info**
（`CODES=8 ADRs=8 MISSING=none`）。
如实边界：验证树无 v4 接线代码，故 **G8 是 5/0/5 而非真实树的 7/0/3**；
验证树未叠 S0-v1~v5 / S1-v1~v4 全量增量，故 gate pass 数低于执行端真实树的 16；
两者 **0 fail 一致**，不构成回归。

## 五、下一轮唯一变量

**S2-GO/v6**：把生产装配从 `InProcessRunner` 切到 `StdCommandRunner` +
`nativeLibraryDir` 路径（真机走 cgo ELF），并补 `FeiyuCore/FeiyuBridge/FeiyuPlayback` 三 tag 埋点
（使 G5-6 成立）；顺带给 `ensure_program()` 加一条诊断日志证实路径真取到。
若 cgo 版真机 7 源仍 `ok:false` → **单列一轮**查 `GODEBUG=netdns=cgo+2` /
Android 17 `getaddrinfo` 限制（DNS runbook §9），不同时改两处。
再往后才是 S3 播放层（同进程 Media3），独立 `:playback` 仍是 P1/S5。

## 六、坐标

`S2-GO/v5 / L1 / INV-08,INV-10 / G9 (+G8,G7, G0/G1/G4/G5) / ADR-0008,ADR-0009 /
build_id 4ad8c7b71e4b…b612ae42 / feiyu.toml 2 码登记`
