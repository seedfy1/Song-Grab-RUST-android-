# S2-GO/v4 开工说明（四件套 · 不写业务接线）

> 轮次 **S2-GO/v4**，唯一变量 = **`StdCommandRunner` Rust 侧 `nativeLibraryDir` 路径接线
> （`ApplicationInfo.nativeLibraryDir` 经 JNI/Context 传入）+ 真机开窗验收**。
> 覆盖目标：**Android 侧树根** `/root/w/gh`。
> `unzip -q feiyu-android-S2-GO-v4.zip -d <Android 侧树根>/`；内容直接在包根，无顶层前缀。
>
> **本包不含业务接线**：按 v4 工单的受控例外，接线由执行端在真机侧落地（Context/JNI 需真机事实源，
> 产出端沙盒无 `gen/android`、无真机）。本包给的是开工所需的门禁、取证、runbook、钉值、口径清理。
> 执行端回交 diff 后，产出端出 **v4 收口包**固化。

## 一、变更文件清单（7 文件：3 新增 + 4 覆盖）

| 文件 | 类别 | 说明 |
|---|---|---|
| `scripts/gate-go-v4.sh` | 新增 | 独立 G8（不覆盖 G7 / 两棵树 gate.sh）；开工 **5 pass / 0 fail / 5 info**，接线后 7 pass / 0 fail / 3 info |
| `scripts/collect-v4-evidence.sh` | 新增 | 固化 adb 取证：pm path / ls -l / mount noexec / **execve --help** / logcat / 人工表模板 |
| `docs/runbooks/FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED.md` | 新增 | v4 错误码 runbook（11 段 + Detect） |
| `docs/version-pins-go-v4.md` | 新增 | v3.1 基线事实 + 两阻断澄清 + 剩余 [U] |
| `docs/runbooks/FEIYU_GO_WX_EXEC_BLOCKED.md` | 覆盖 | **修正 v3 错误口径**（见 §二） |
| `.github/workflows/go-apk.yml` | 覆盖 | 仅清 step 名 G6 残留 + artifact 路径加 `v4-evidence/`；**调用与 job 不变** |
| `S2-GO-V4-DELIVERY.md` | 新增 | 本文件 |

**未动**：`src-tauri/**` 业务代码、`contracts/feiyu.toml` 与 6 份生成物、
`docs/error-codes.md`、`scripts/gate-go-v3.sh`、`scripts/pack-go-elf.sh`、
`scripts/check_elf_alignment.sh`、`docs/version-pins-go-v3.md`、`docs/decisions/ADR-0009.md`、
Android 侧 `android.yml`、Go 独立根整棵、冻结归档（S2-p1-v1 / S2-p2-p5-v1 / Q 组 22 项 / 四源骨架）。

## 二、改动说明 + 归因假设

**v3.1 回执全部采纳**：run 53124416129 success、head `c216269800`、0 新增 error_code、
G7 7 pass/0 fail/2 info（本机与 CI 逐字节同）、Android 树 gate 16 pass/5 skipped/3 info/0 fail、
四证 ALIGNED、merged manifest 注入、zip entry Defl:N、幂等 `patched=0`、android-gate 三 job 不回归。
**AGP 收敛已闭环**，v4 不再碰打包形态。

**我认的两处口径账**：
1. v3 的 `FEIYU_GO_WX_EXEC_BLOCKED.md` 头部写「本树无 `contracts/feiyu.toml`」——**错的**。
   Android 侧树从 S1/v5 起就有 `contracts/feiyu.toml` 与 `docs/error-codes.md`。
   已改回字典 §3 流程。这影响 v4 错误码登记方式，不是文字洁癖。
2. `go-apk.yml` 步骤 9 名仍带 `G0/G1/G4/G5/G6`，实际调用早已是 `G0 G1 G4 G5`（回执 §6.2/§7③ 也点出）。
   本包只清名字，不动调用；G8-6 加防回退守卫。

**错误码闭环路径（字典 §3，收口包执行）**：
`FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED` → 改 `contracts/feiyu.toml` → 跑 `gen-contracts.sh`
（重生成 6 份产物，`CONTRACTS_OK: 6`）→ 本包已给 runbook → **G5-5** 验字典无孤儿码、runbook 存在、ADR 可追溯。
开工包**不擅自改契约真相**，避免与执行端接线 diff 撞变量。

**两个真机阻断其实是一个（关键澄清）**：回执把
「Shizuku none / 无 adb」与「71 MB APK ~10 KB/s 未拉到设备」并列。
实际上**一旦有 adb 通道，`adb install -r <主机路径>` 从主机推送 APK，根本不需要把 71MB 拉进手机**。
通道可选：Termux `android-tools` 的 adb / Shizuku 起服务 / Android 11+ 无线调试 `adb pair`+`adb connect` /
另一台主机 adb 连手机。产出端不代选；`collect-v4-evidence.sh` 无 adb 时输出 `BLOCKED_ADB_MISSING` 并退出 2。

**归因**：v3.1 解决"进得了包且形态正确"；v4 只剩"路径指得对、且 exec 得动"。
`execve --help` 那一行是 G7/G8 两处 info 位共同指向的唯一硬证据。

## 二b、消歧表（两棵树 / 旧件 / 字段）

| 易混点 | 裁定 |
|---|---|
| **两棵树** | Go 独立根（`/root/w/go-base`，产 `.so`，G0/G1/G4/G5/G6 那份 gate.sh）↔ **Android 侧树**（本包覆盖目标，`gen/android` / 出 APK / 开窗） |
| 三份门禁 | `gate.sh`（Android 树，G0/G1/G4/G5）、`gate-go-v3.sh`（G7）、`gate-go-v4.sh`（G8）——互不覆盖 |
| v3 W^X runbook ↔ v4 路径 runbook | 前者管**形态**（jniLibs / W^X / AGP 写法），后者管**接线**（nativeLibraryDir 经 JNI/Context）；不要混用 |
| `EXEC-AGENT-PROMPT-S2.md` | **整体作废**（Rust 五源轮次历史件），不要复制、不要按它跑 39/0 门禁 |
| v2 包 sha | 产出端 7,523,610 B / `13885160…bd0`（含 §二b）；设备侧 7,522,900 B / `df92ccf9…012` → 投递未同步，仅澄清文字差异，不要求重跑 |
| 工单 `commit` / `run id` | Go 独立根无 `.git`；未 push 写 `commit=N_A` / `run id=无 CI run` |
| `p_align` | v2 build.log 已如实贴；打包侧 `zipalign -c -P 16` / `check_elf_alignment.sh` 在 v3.1 已过，v4 不重跑出包 |

## 三、你要执行的命令

```bash
unzip -q feiyu-android-S2-GO-v4.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/gate-go-v4.sh > gate-g8.json      # 贴 JSON 摘要，0 fail
# 开工前先解 adb 通道（Shizuku / 无线调试 / 外部主机），APK 由 adb install -r 推送
# 落地 src-tauri 内 L1 接线 diff（受控例外，只此一处）
bash scripts/collect-v4-evidence.sh app-universal-debug.apk v4-evidence
# 回填 v4-evidence/window-acceptance.md 的 6 条盲区与 7 源表
```
CI 不必重跑出包（v3.1 的 `go-apk.yml` 已 success，本包只清 step 名）；
若要顺带复核，push 后 run 应仍 success 且 step 名无 G6。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | `unzip -l` 无顶层前缀；7 文件全 ASCII |
| 2 | G8 | `gate-g8.json` **0 fail**；开工 **5 pass + 5 info**（`wiring_present`/`wiring_no_writable_release` 未写时是 info，不阻断开工）；接线后两项转 pass → **7 pass + 3 info** |
| 3 | 接线 | diff 只列 `src-tauri` 内 L1 一处；路径来自 `ApplicationInfo.nativeLibraryDir`；无自释放/可写目录 exec 字样 |
| 4 | **execve** | `EXECVE_REALITY=PASS`（`--help` 真实输出，非 EACCES）；`ls -l` 权限位 + `mount\|grep noexec` 在案 |
| 5 | 7 源 | 逐源 HTTP 状态 / 业务 code / 条数 / 耗时；酷狗 `mobilecdn` IPv6 无响应为观察项，如实写 |
| 6 | 开窗 6 条 | 熄屏 ≥600000ms 不断音 / 通知锁屏控件 / 切应用返回 / 厂商 ROM 省电 / 通知点击恢复 / 旋转字体缩放重建 |
| 7 | 证据 | `v4-evidence/` 含 `evidence.log`、`ls-native-lib.txt`、`mount.txt`、`execve-help.txt`、两份 logcat、`window-acceptance.md` |
| 8 | 单变量 | 未动业务代码以外的既有文件、契约真相、冻结归档；G7 与 v3.1 一致 |

**如实边界**：产出端无 Go 工具链、无 `gen/android`、无真机、无 adb，
本包**不含 `.so`、不含 APK、不含接线代码、不宣称 execve 通过**；
G8 三个 `info` 位固定留给真机，`info` 不算 pass；`skipped`/`info` 均不计入 pass。

我侧自检：2 个新 `.sh` `bash -n` 过；完整验证树（v3 8 文件 + v3.1 覆盖 + v4 覆盖）
`gate-go-v4.sh` 实跑 **5 pass / 0 fail / 5 info**（开工态，接线后 7/0/3）；YAML 单 job `go-apk` 且 step 名无 G6；
`collect-v4-evidence.sh` 无 adb 分支实跑得 `BLOCKED_ADB_MISSING` + `EVIDENCE_SUMMARY=blocked_no_adb`。

## 五、下一轮唯一变量

**v4 收口包**（执行端回交接线 diff + 真机证据后）：按字典 §3 登记
`FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED`、重生成契约产物、把 G8 三 info 中的
`execve_reality` 固化为门禁项，并回填 `version-pins-go-v4.md` 的 [U]。
若 `execve` 实测 FAIL → **单列一轮**查 `PT_INTERP=/system/bin/linker64` 与 `ET_DYN` 加载差异
（v4 runbook §9），不同时改两处。再下一轮才是 S3 播放层（同进程 Media3），
独立 `:playback` 仍是 P1/S5，不提前混。

## 六、坐标

`S2-GO/v4 / L1 / INV-08,INV-10 / G8 (+G7, Android 树 G0/G1/G4/G5) / ADR-0008,ADR-0009 / build_id c216269800…b4124`
