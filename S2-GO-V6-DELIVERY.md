# S2-GO/v6 开工说明（四件套 · 唯一变量 = 生产装配切到 cgo ELF）

> 覆盖目标：**Android 侧树根** `/root/w/gh`。
> `unzip -q feiyu-android-S2-GO-v6.zip -d <Android 侧树根>/`；内容直接在包根，无顶层前缀。
>
> **本包不直接改业务代码全文**：v4 的 `nativeLibraryDir` 接线（commit `4ad8c7b71e4b`，
> `embedded_sidecar.rs` +53 −1）只在执行端真实树里，产出端验证树没有该全文，
> 直接覆盖 `lib.rs` / `commands.rs` / `embedded_sidecar.rs` 会**回退接线**。
> 故给**幂等补丁脚本**由执行端在真实树跑（受控例外延续 v4 口径），
> 脚本带前置断言与后置守卫，不覆盖接线文件。

## 一、变更文件清单（8 文件：全新增）

| 文件 | 说明 |
|---|---|
| `scripts/switch-to-std-runner.sh` | 幂等切 `InProcessRunner`→`StdCommandRunner`（7 锚点），前置断言 v4 接线在场 |
| `scripts/add-log-tags.sh` | 新增 `l0/android_log.rs` + 三 tag 插桩；零新增 crate 依赖 |
| `scripts/pack-cgo-elf.sh` | v5 cgo ELF 落 `third_party/` + `jniLibs`；不碰 manifest/gradle |
| `scripts/verify-v6-apk.sh` | 四证 + `check_elf_alignment` + 三 tag logcat + App 内 7 源模板 |
| `scripts/gate-go-v6.sh` | 独立 G10（7 pass / 0 fail / 4 info） |
| `.github/workflows/go-apk-v6.yml` | 跨 run 拉 cgo ELF、重出 APK、四证复跑；**不覆盖 go-apk.yml** |
| `docs/version-pins-go-v6.md` | v5 基线 + 切换锚点 + 三 tag 口径 + 剩余 [U] |
| `S2-GO-V6-DELIVERY.md` | 本文件 |

**未动**：`src-tauri/**` 业务代码、`embedded_sidecar.rs`（v4 接线）、
`contracts/feiyu.toml` 与 6 份生成物、`docs/error-codes.md`、
`scripts/gate.sh`、`gate-go-v3/v4/v5.sh`、`pack-go-elf.sh`、
`check_elf_alignment.sh`、`collect-v4-evidence.sh`、
`.github/workflows/go-apk.yml`、`android.yml`、ADR-0008/0009、
既有 version-pins 四份、Go 独立根整棵、冻结归档、
`EXEC-AGENT-PROMPT-S2.md`（**整体作废**，不要复制、不要按它跑 39/0 门禁或五源 provider）。

## 二、改动说明 + 归因假设

**v5 回执逐条采纳**：CI run 53216478818 success、cgo ELF 12,200,384 B / sha `006b6aa6…`、
`CGO_ENABLED=1` / bionic NEEDED / 4×0x4000、真机 **7/7 `ok:true` 条数 3**、
`GODEBUG=netdns=2` 实证 `hostLookupOrder = cgo`、G9 6/0/3、G8 7/0/3、G7 7/0/2、
gate 16/0/8、`CONTRACTS_OK: 6`、0 新增运行期错误码、Shizuku 不需。
**DNS 根因闭环，v6 不再碰 DNS 与 cgo 编译口径。**

**唯一变量的归因**：v5 真机 7/7 是把 cgo ELF 推到 `/data/local/tmp` 直接跑出来的，
**未进 APK、未切 runner**；`lib.rs:85-91` / `l5/commands.rs:674-677` 仍是
`InProcessRunner::default()`，`for_source` 的 `program` 被进程内 runner 忽略，
v4 接好的 `ensure_program() → nativeLibraryDir` 路径没用上。
→ v6 只做「让业务真走它」这一件事，不扩散到 DNS / 播放层 / 端点。

**切换为什么用脚本而不是覆盖文件**（我认的边界账）：产出端验证树是
214 业务基线 + S1-v5 增量 + v3/v3.1/v4/v5 产出包，`embedded_sidecar.rs` 仍是
`rust://` 内嵌标识；执行端真实树才有 v4 的 +53 −1 接线。
覆盖 = 回退。脚本按 7 个精确锚点改 `lib.rs`/`commands.rs`，
先断言 `nativeLibraryDir` 在场且 `rust://` 标识已消失，再换 use 路径与类型名，
后置守卫复查无残留、接线文件未动。**幂等**，重复跑打印 `SWITCH_ALREADY_DONE`。

**三 tag 埋点**：树内无 `tauri-plugin-log`，故零新增 crate 依赖，
`#[cfg(target_os="android")]` 直接调 bionic `__android_log_write`；
`FeiyuPlayback` 只出一条「播放层 S3 未落地」如实诊断，**不伪造播放事件**。
`log_init()` 挂在组合根 `run()` 开头。
如实风险：链接需 liblog，若报 undefined symbol → **单列一轮**查 `-llog`，不同时改两处。

**单变量口径**：本轮「runner 类型切换 + 三 tag 证据埋点 + ELF 进包 + 四证复跑」是
回执 §9 列的同一逻辑变量的必要伴随件（埋点/四证是证据位，不是业务变量），
不新增错误码、**不改契约真相与生成物**，`CONTRACTS_OK: 6` 保持。
v6 真机若冒新错误码，单列一轮按 INV-08 + 字典 §3 处理。

## 二b、消歧表（两棵树 / 旧件 / 字段）

| 易混点 | 裁定 |
|---|---|
| **两棵树** | Android 侧树（本包覆盖目标）↔ Go 独立根 `/root/w/go-base`（含 `go-src/`，v5 推 `go-cgo` 分支）。v6 不再动 Go 独立根 |
| 四份门禁 | `gate.sh`(G0/G1/G4/G5) / `gate-go-v3.sh`(G7) / `v4`(G8) / `v5`(G9) / `gate-go-v6.sh`(G10)，互不覆盖 |
| `pack-cgo-elf.sh` ↔ `pack-go-elf.sh` | 前者只换 ELF 文件；后者是 v3.1 的 manifest 清理 + `useLegacyPackaging` 收敛（幂等，CI 仍照跑） |
| `go-apk-v6.yml` ↔ `go-apk.yml` | 新 workflow 独立，**不改** v3.1 那份；跨 run 拉 cgo artifact |
| v5 7/7 表 | 是 `/data/local/tmp` 直跑 ELF，不是 App 内 7 源；v6 的 `app-7source.md` 才是生产路径证据 |
| `EXEC-AGENT-PROMPT-S2.md` | 整体作废 |
| 工单 `commit` / `run id` | Go 独立根本无 `.git`（v5 临时 git init 仅推 `go-cgo` 分支）；未 push 写 `N_A` / `无 CI run` |

## 三、你要执行的命令

```bash
unzip -q feiyu-android-S2-GO-v6.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/switch-to-std-runner.sh        # 前置断言 v4 接线；打印 SWITCH_OK
bash scripts/add-log-tags.sh               # 三 tag 插桩；打印 TAGS_OK
bash scripts/gate-go-v6.sh > gate-g10.json # 7 pass / 0 fail / 4 info
bash scripts/gen-contracts.sh --check      # CONTRACTS_OK: 6（本包不改契约真相）
bash scripts/gate-go-v5.sh > gate-g9.json  # 不回归 6/0/3
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
# push 触发 go-apk-v6.yml（workflow_dispatch 可传 cgo_run_id=53216478818）
# 取 go-apk-v6 artifact 里 APK 后：
bash scripts/verify-v6-apk.sh <apk> v6-evidence
adb install -r <apk>
adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d
# 回填 v6-evidence/app-7source.md（App 内触发试搜）
```

`go-apk-v6.yml` 的跨 run `download-artifact@v4` 需 `actions:read`；
失败时 `pack-cgo-elf.sh` 会如实报 `FATAL_CGO_ELF_MISSING`，备选是把 v5 的 cgo ELF
放到 `third_party/libmusic-dl-sidecar.so` 后 push，既有 `go-apk.yml` 的 `find` 会命中
（此时四证照跑，但 `verify-v6-apk.sh` 要单独跑）。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | 无顶层前缀；8 文件全 ASCII；未覆盖 v4 接线文件 |
| 2 | 切换 | `SWITCH_OK`；`lib.rs`/`commands.rs` 无 `InProcessRunner` 残留；`embedded_sidecar.rs` 接线仍在；`Cargo.toml` 未动 |
| 3 | 门禁 | G10 **7 pass / 0 fail / 4 info**；G9/G8/G7 与 `gate.sh` 不回归；`CONTRACTS_OK: 6` |
| 4 | ELF 进包 | `CGO_ELF_IN_APK=PASS`（sha `006b6aa6…`）；四证 + `zipalign -c -P 16` + `check_elf_alignment: ALIGNED`；merged manifest `extractNativeLibs=true` |
| 5 | **三 tag** | `logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d` 三 tag 各 ≥1 行 → G5-6 成立 |
| 6 | **App 内 7 源** | 前端触发试搜，7 源逐源条数/业务 code/耗时；logcat `FeiyuCore` 有 `call command=... source=...` 证明走了 `StdCommandRunner` |
| 7 | 开窗回归 | 切应用返回、旋转/字体缩放重建（v4 已过，只回归）；播放层 4 条仍 N/A（S3） |
| 8 | 单变量 | 未动 DNS 口径、cgo 编译链、`go-apk.yml`、`src-tauri` 其它业务代码、冻结归档 |

**如实边界**：产出端无 Go 工具链、无 NDK、无真机、无联网，
**不含 cgo ELF、不含 APK、不宣称切换/三 tag/App 内 7 源已通**；
G10 四个 `info` 位（`runner_switch_reality` / `three_tags_reality` /
`app_7source_replay` / `window_acceptance`）固定留给真机，`info` 不算 pass；
`skipped`/`info` 均不计入 pass。

我侧自检：5 个新 `.sh` `bash -n` 全过；新 YAML 解析得单 job `go-apk-v6`；
完整验证树（214 基线 + S1-v5 + v3/v3.1/v4/v5/v6 覆盖）`gen-contracts.sh --check` 得
`CONTRACTS_OK: 6`、G10 实跑 **7 pass / 0 fail / 4 info**、G9/G8/G7 与
`gate.sh G0 G1 G4 G5` **0 fail**；
4 个补丁脚本在模拟树实跑：无 v4 接线时如实 `FATAL_V4_WIRING_ABSENT`，
模拟接线后切换 7 锚点全中、幂等复跑 `SWITCH_ALREADY_DONE`、三 tag 落位且
`TAGS_PRESENT=3/3`、ELF 就位 `CGO_ELF_PACK_OK`；
实跑抓出并修掉 `add-log-tags.sh` 在缺 `l0/` 目录时的落盘健壮性问题（已复跑通过）。

## 五、下一轮唯一变量

**S3 播放层**（同进程 Media3）+ 开窗 4 条播放盲区；独立 `:playback` 仍是 P1/S5，不提前混。
若 v6 真机出现新错误码 → 单列一轮按 INV-08 + 字典 §3 登记；
若 `__android_log_write` 链接失败 → 单列一轮查 `-llog`；
若 App 内 7 源仍不走 StdCommandRunner → 单列一轮查 `ensure_program()` 诊断日志
（v6 只切 runner，不额外加日志以免扩散变量）。

## 六、坐标

`S2-GO/v6 / L1,L5 / INV-08,INV-10 / G10 (+G9,G8,G7,G0/G1/G4/G5) /
ADR-0008,ADR-0009 / build_id 006b6aa6…c366c (cgo ELF) / 不改契约真相`
