# S2-GO/v6.1 收口说明（四件套 · 唯一变量 = 修前置断言误报）

> 覆盖目标：**Android 侧树根** `/root/w/gh`。
> `unzip -q feiyu-android-S2-GO-v6.1.zip -d <Android 侧树根>/`；内容直接在包根，无顶层前缀。
> **v6 的其余 7 个文件一个都不动**（含 `S2-GO-V6-DELIVERY.md`、G10、workflow、
> `add-log-tags.sh`、`pack-cgo-elf.sh`、`verify-v6-apk.sh`、钉值表）。

## 一、变更文件清单（2 文件：1 覆盖 + 1 新增）

| 文件 | 类别 | 说明 |
|---|---|---|
| `scripts/switch-to-std-runner.sh` | 覆盖 | 只改前置断言 1 的第二段（原 37–41 行）；切换逻辑 7 锚点、幂等、后置守卫**逐字不动** |
| `S2-GO-V6.1-DELIVERY.md` | 新增 | 本文件 |

**未动**：v6 的 `add-log-tags.sh` / `pack-cgo-elf.sh` / `verify-v6-apk.sh` /
`gate-go-v6.sh` / `go-apk-v6.yml` / `version-pins-go-v6.md` / `S2-GO-V6-DELIVERY.md`；
`src-tauri/**`（含 v4 接线 `embedded_sidecar.rs`）、契约真相与 6 生成物、
字典、runbook、两棵树既有 gate.sh、冻结归档、
`EXEC-AGENT-PROMPT-S2.md`（整体作废）。

## 二、改动说明 + 归因假设

**工单 §6.1 的归因照单采纳**：原断言
`grep -q 'rust://music-dl-sidecar-rs' "$ES"` 把「文件里存在回落常量」误当成
「`ensure_program()` 返回 `rust://`」。真实树 v4 接线
（commit `4ad8c7b71e4b`，`embedded_sidecar.rs:13` 的 `RUST_IN_PROCESS_PROGRAM`）
只是**非 Android / 取不到路径时的回落标识**；Android 分支先读
`android_native_library_dir()`、`candidate.is_file()` 后返回真实 `.so` 路径。
产出端验证树无 v4 接线，全文件 grep 在那儿成立、在真实树误报 —— **是我脚本的语义失配，不是业务代码缺陷、不是 DNS/cgo 回归**。我认账。

**修法（结构校验替代字面 grep）**：提取 `ensure_program()` 函数体（括号平衡），
要求同时满足 5 条并打印 `CHECK` 明细：
`android cfg 分支 / nativeLibraryDir / candidate.is_file() / join(GO_SIDECAR_FILE_NAME 或 .so 名) /
candidate 返回早于 RUST_IN_PROCESS_PROGRAM 回落`。
满足则打印 `WIRING_SHAPE=...rust:// 仅非 Android 回落常量` 并继续切换；
不满足仍报 **`FATAL_STILL_IN_PROCESS_MARKER=1`**（字面量保留，G10 `switch_guard` 静态检查不失效）。
纯验证树仍由第一段 `FATAL_V4_WIRING_ABSENT` 拦下，不被这次放宽放过。

**工单 §7.2 两条非阻断观察，本轮如实登记、不动**：
1. `go-apk-v6.yml` 未显式 `setup-java` / `setup-node` / `setup-python`
   （`go-apk.yml` 显式钉 JDK 17 / Node 24 / Python 3.12）。
   本轮按单变量不动 workflow；CI 若因 runner 预装版本差异失败，单列一轮钉版本。
2. **G10 `switch_guard` 是脚本静态检查**：v6 首跑 `switch` 失败时 G10 仍 7/0/4，
   不构成「切换已成功」的证据。本轮同样不动 G10；
   `SWITCH_OK`/`SWITCH_EXIT` 才是切换证据，G10 的四个 `info` 位仍只留真机。

**单变量口径**：本轮只修断言触发条件，不改切换产物、不改 CI、不改埋点、
不改打包、不新增错误码、不改契约真相与生成物（`CONTRACTS_OK: 6` 保持）。
工单 §6.2 已过的 `TAGS_OK` / G10 7/0/4 / G9 6/0/3 / gate 16/0/8 /
`CGO_ELF_PACK_OK` / `bash -n` 全保留，不重跑、不覆盖。

## 二b、消歧表

| 易混点 | 裁定 |
|---|---|
| `rust://` 常量 | 真实树允许保留（非 Android 回落）；**禁止**的是 `ensure_program` 的 Android 分支不返回 nativeLibraryDir 路径 |
| `FATAL_STILL_IN_PROCESS_MARKER` | 错误码名保留，触发条件由「全文件 grep」改为「函数体结构校验」 |
| G10 7/0/4 | 是开工包形态守卫，不代表 `SWITCH_OK`；切换证据只看 `runner-switch.log` |
| v5 的 7/7 表 | `/data/local/tmp` 直跑 ELF，不是 App 内 7 源；v6.1 不混这个证据 |
| `EXEC-AGENT-PROMPT-S2.md` | 整体作废 |
| 工单 `commit` / `run id` | 本轮未 push 写 `N_A` / `无 CI run` |

## 三、你要执行的命令（按工单 §8 原序）

```bash
unzip -q feiyu-android-S2-GO-v6.1.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/switch-to-std-runner.sh        # 期望 SWITCH_OK + WIRING_SHAPE 行
bash scripts/add-log-tags.sh               # 已 TAGS_OK，幂等复跑即可
bash scripts/gate-go-v6.sh > gate-g10.json # 7 pass / 0 fail / 4 info
bash scripts/gen-contracts.sh --check      # CONTRACTS_OK: 6
bash scripts/gate-go-v5.sh > gate-g9.json ; bash scripts/gate.sh G0 G1 G4 G5 > gate.json
# FEIYU_GO_ELF 已就位则不必重跑 pack-cgo-elf.sh（幂等，跑了也无害）
git add -A && git commit -m 'S2-GO/v6.1: fix ensure_program precheck for real-tree v4 wiring' && git push
# push 触发 go-apk-v6.yml（workflow_dispatch 可传 cgo_run_id=53216478818）
# 取 go-apk-v6 artifact 的 APK 后：
bash scripts/verify-v6-apk.sh <apk> v6-evidence
adb install -r <apk>
adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d
# 回填 v6-evidence/app-7source.md（App 内触发试搜）
```

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | 无顶层前缀；2 文件全 ASCII；v6 其余 7 文件 hash 不变 |
| 2 | **断言修正** | `runner-switch.log` 无 `FATAL_STILL_IN_PROCESS_MARKER`；有 `CHECK ... True` 全项 + `WIRING_SHAPE` + `SWITCH_OK` |
| 3 | 切换 | 7 锚点全中（`lib.rs` 4 / `commands.rs` 3）；无 `InProcessRunner` 残留；`embedded_sidecar.rs` 接线未动 |
| 4 | 门禁不回归 | G10 7/0/4、G9 6/0/3、G7 7/0/2、`gate.sh` 0 fail、`CONTRACTS_OK: 6` |
| 5 | APK | `go-apk-v6` success；`CGO_ELF_IN_APK=PASS`、四证、`zipalign -c -P 16`、`check_elf_alignment: ALIGNED` |
| 6 | **真机** | 三 tag 各 ≥1 行（G5-6 成立）；App 内 7 源 + `FeiyuCore` 的 `call command=... source=...` 证明走了 `StdCommandRunner`；开窗回归 2 条；播放层 4 条仍 N/A（S3） |

**如实边界**：产出端无 Go 工具链、无 NDK、无真机、无联网，
**不含 cgo ELF、不含 APK、不宣称切换/三 tag/App 内 7 源已通**；
本包只在模拟树上验证了断言三态与切换幂等，真机/CI 结论由执行端给。
`info` 不算 pass；`skipped`/`info` 均不计入 pass。

我侧自检（模拟树 3 态）：
A 纯验证树 → `FATAL_V4_WIRING_ABSENT` / EXIT=2；
B 伪造树（有 `nativeLibraryDir` 字样但 `ensure_program` 仍回落 `rust://`）→
`CHECK` 五项 False → `FATAL_STILL_IN_PROCESS_MARKER=1` / EXIT=2；
C 真实树 v4 接线形态 → `CHECK` 五项 True + `WIRING_SHAPE` + 7 锚点全切 +
`GUARD` + `SWITCH_OK`，幂等复跑 `SWITCH_ALREADY_DONE`。
完整验证树叠加本包后：`CONTRACTS_OK: 6`、G10 **7/0/4**、G9 6/0/3、
G7 7/0/2、`gate.sh G0 G1 G4 G5` **0 fail**；`bash -n` 过。

## 五、下一轮唯一变量

**S3 播放层**（同进程 Media3）+ 开窗 4 条播放盲区；独立 `:playback` 仍 P1/S5，不提前混。
v6.1 之后若 CI 报 `__android_log_write` 的 `-llog` undefined symbol、
`go-apk-v6.yml` 因 runner 预装版本差异失败、或 App 内 7 源仍未走
`StdCommandRunner` → **各单列一轮**（分别查链接参数 / 钉 setup-* / 加
`ensure_program()` 诊断日志），不同时改两处；真机冒新错误码单列一轮按 INV-08 + 字典 §3 登记。

## 六、坐标

`S2-GO/v6.1 / L1 / INV-08, INV-10 / G10 (+G9, G8, G7, G0 G1 G4 G5) /
ADR-0008, ADR-0009 / build_id=N_A（本轮未 push）/ 不改契约真相`
