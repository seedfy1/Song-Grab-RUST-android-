# S2-GO/v6.2 收口说明（四件套 · 唯一变量 = 反转 R01 静态守卫）

> 覆盖目标：**Android 侧树根** `/root/w/gh`。
> `unzip -q feiyu-android-S2-GO-v6.2.zip -d <Android 侧树根>/`；内容直接在包根，无顶层前缀。
> **v6 / v6.1 的全部文件、业务代码、脚本、CI、契约一律不动。**

## 一、变更文件清单（2 文件：1 覆盖 + 1 新增）

| 文件 | 类别 | 说明 |
|---|---|---|
| `tests/test_rust_sidecar_static.py` | 覆盖 | **只改 R01 块**（原 30–35 行）及其上方注释；新增 1 行 `cmds = read('src-tauri/src/l5/commands.rs')`；R02~R14 与文件尾汇总**逐字不动** |
| `S2-GO-V6.2-DELIVERY.md` | 新增 | 本文件 |

**未动**：`src-tauri/**`（含 v4 接线 `embedded_sidecar.rs`、v6.1 切换后的 `lib.rs`/`commands.rs`）、
`contracts/feiyu.toml` 与 6 生成物、`docs/error-codes.md` 与 runbook、
`scripts/**`（含 `switch-to-std-runner.sh`、`add-log-tags.sh`、`pack-cgo-elf.sh`、
`verify-v6-apk.sh`、`gate.sh`、G7/G8/G9/G10）、`.github/workflows/**`（含 `go-apk-v6.yml`）、
各交付说明与钉值表、ADR-0008/0009、冻结归档、
`EXEC-AGENT-PROMPT-S2.md`（整体作废）。

## 二、改动说明 + 归因假设

**工单 §6.1/§7 的归因照单采纳，我认账**：`tests/test_rust_sidecar_static.py:30-35` 的
R01 是 **S1/v5 进程内装配期的正向断言**，v6.1 按 ADR-0008/0009 把生产装配切到
`StdCommandRunner` 后必然失败（执行端实测 13 PASS / 1 FAIL）。这是
**路线反转后漏反转的静态守卫**，与 S0 TLS 切换时 A5 断言反转同性质，
不是业务代码缺陷、不是 DNS/cgo 回归、不是切换产物回退。

**为什么产出端 v6.1 自检没暴露**（工单 §6.1 已点破，本轮修正自检口径）：
产出端完整验证树的 `embedded_sidecar.rs` 无 v4 接线，`switch-to-std-runner.sh`
被 `FATAL_V4_WIRING_ABSENT` 拦下，**从未在「切换后」的树上跑过 `gate.sh`**，
所以 v6.1 报「0 fail」并不覆盖真实树的 R01 状态。本轮补上了切换后模拟树的实测（§四）。

**反转后的 R01**（不放宽、不删除，换成新代次正向断言，并覆盖两个装配文件）：

- `lib.rs` 与 `commands.rs` 各有 `use crate::l1::process_runner::StdCommandRunner;`、
  `StdCommandRunner::default()`、`MusicDlSidecar<StdCommandRunner>`
- 两文件均无 `use crate::l1::rust_sidecar_runner::InProcessRunner;`、
  `InProcessRunner::default()`；`lib.rs` 无 `MusicDlSidecar<InProcessRunner>`
- 注释注明：`l1/music_dl_sidecar.rs` 的 `impl Default for MusicDlSidecar<InProcessRunner>`
  是**非生产遗留**（R09 仍检查它），不参与本条「生产装配」断言

**单变量口径**：本轮只改这一处测试守卫；不新增错误码、不改契约真相与生成物
（`CONTRACTS_OK: 6` 保持）、不动 `go-apk-v6.yml`。
工单 §6.2 已通过项（`SWITCH_OK` 7 锚点、`TAGS_OK`、G10 7/0/4、G9 6/0/3、
`CONTRACTS_OK: 6`、`CGO_ELF_PACK_OK`、`bash -n`）全部保留，不重跑、不覆盖。
§7.2 两条非阻断观察（workflow 未显式 setup-*、G10 `switch_guard` 属静态检查）继续登记不动。

## 二b、消歧表

| 易混点 | 裁定 |
|---|---|
| R01 反转 ≠ 放宽门禁 | 未切换树仍 FAIL（本次实测 A 态），只是正向断言换成新代次 |
| R02~R14 | 逐字不动；执行端实测真实树 13 PASS，反转 R01 后应为 **14 PASS / 0 FAIL** |
| `MusicDlSidecar<InProcessRunner>` | 仍存在于 `l1/music_dl_sidecar.rs` 的 Default impl（非生产遗留，R09 守卫）；R01 只查 `lib.rs` 生产装配 |
| G10 7/0/4 | 开工包形态守卫，不代表 `SWITCH_OK`；切换证据只看 `runner-switch.log` |
| 产出端验证树 | 仍无 v4 接线、未切换 → **叠本包后 `gate.sh` 会报 1 个 R01 fail（预期，正是守卫生效）**；「切换后 0 fail」由模拟树给 |
| `EXEC-AGENT-PROMPT-S2.md` | 整体作废 |
| 工单 `commit` / `run id` | 本轮未 push 写 `N_A` / `无 CI run` |

## 三、你要执行的命令（按工单 §8 原序）

```bash
unzip -q feiyu-android-S2-GO-v6.2.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/gate.sh G0 G1 G4 G5 > gate.json      # 期望 0 fail（R01 已反转）
bash scripts/gate-go-v6.sh > gate-g10.json        # 7/0/4 不回归
bash scripts/gate-go-v5.sh > gate-g9.json ; bash scripts/gen-contracts.sh --check
git add -A && git commit -m 'S2-GO/v6.2: invert R01 static guard to StdCommandRunner production wiring' && git push
# push 触发 go-apk-v6.yml（workflow_dispatch 可传 cgo_run_id=53216478818）
# 取 go-apk-v6 artifact 的 APK 后：
bash scripts/verify-v6-apk.sh <apk> v6-evidence
adb install -r <apk>
adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d
# 回填 v6-evidence/app-7source.md（App 内触发试搜）
```

`switch-to-std-runner.sh` / `add-log-tags.sh` / `pack-cgo-elf.sh` 已在 v6.1 本轮前跑过并
`SWITCH_OK` / `TAGS_OK` / `CGO_ELF_PACK_OK`，**不必重跑**（幂等，跑了也无害）。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | 无顶层前缀；2 文件全 ASCII；v6/v6.1 文件 hash 不变 |
| 2 | **R01 反转** | `gate.json` **0 fail**；该套件 **14 PASS / 0 FAIL**；`runner-switch.log` 的 `SWITCH_OK` 与 7 锚点仍成立 |
| 3 | 守卫有效性 | 反转后的 R01 在「未切换」树上仍 FAIL（产出端 A 态实测，非恒真断言） |
| 4 | 门禁不回归 | G10 7/0/4、G9 6/0/3、G7 7/0/2、`CONTRACTS_OK: 6`、`CODES=8 ADRs=8 MISSING=none` |
| 5 | APK | `go-apk-v6` success；`CGO_ELF_IN_APK=PASS`、四证、`zipalign -c -P 16`、`check_elf_alignment: ALIGNED`、merged manifest `extractNativeLibs=true` |
| 6 | **真机** | 三 tag 各 ≥1 行（G5-6 成立）；App 内 7 源条数/业务码/耗时 + `FeiyuCore` 的 `call command=... source=...` 证明走了 `StdCommandRunner`；开窗回归 2 条；播放层 4 条仍 N/A（S3） |

**如实边界**：产出端无 Go 工具链、无 NDK、无真机、无联网，
**不含 cgo ELF、不含 APK、不宣称 CI/三 tag/App 内 7 源已通**；
本包只在模拟树上验证断言反转与门禁，CI/真机结论由执行端给。
`info` 不算 pass；`skipped`/`info` 均不计入 pass。

我侧自检（两态 + 全套，不再只报未切换树的 0 fail）：
- **A 态**（完整验证树叠本包、未切换）：该套件 `FAIL R01` / EXIT=1 → 守卫有效
- **B/C 态**（模拟 v4 接线 + v6.1 脚本切换 7 锚点）：`SWITCH_OK`，
  反转后套件 **14 PASS / 0 FAIL**，`gate.sh G0 G1 G4 G5` **0 fail**
  （`CODES=8 ADRs=8 MISSING=none`）
- G10 **7/0/4**、G9 6/0/3、G8 5/0/5、G7 7/0/2 不回归；`CONTRACTS_OK: 6`；
  `py_compile` 过；包内 2 文件 hash 与 v6/v6.1 无关文件逐项不冲突

## 五、下一轮唯一变量

**S3 播放层**（同进程 Media3）+ 开窗 4 条播放盲区；独立 `:playback` 仍 P1/S5，不提前混。
v6.2 之后若 CI 报 `__android_log_write` 的 `-llog` undefined symbol、
`go-apk-v6.yml` 因 runner 预装版本差异失败、或 App 内 7 源仍未走
`StdCommandRunner` → **各单列一轮**（分别查链接参数 / 钉 setup-* / 加
`ensure_program()` 诊断日志），不同时改两处；真机冒新错误码单列一轮按 INV-08 + 字典 §3 登记。

## 六、坐标

`S2-GO/v6.2 / T / INV-08, INV-10 / G1 (+G10, G9, G8, G7, G0 G4 G5) /
ADR-0008, ADR-0009 / build_id=N_A（本轮未 push）/ 不改契约真相`
