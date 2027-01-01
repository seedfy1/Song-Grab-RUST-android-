# S2-GO/v3 交付说明（四件套 · ELF 进包 + W^X / 子进程验收链）

> 轮次 **S2-GO/v3**，唯一变量 = **把 v2 的 Go ELF 以可被 exec 的 native lib 形态进包并出 APK**。
> **覆盖目标：Android 侧树根**（S1/v5 那棵树 / GitHub 仓库 `Song-Grab-RUST-android-`）。
> 包内容**直接位于包根**：`unzip -q feiyu-android-S2-GO-v3.zip -d <Android 侧树根>/`。
> 全部为**新增文件**，不覆盖任何既有 `gate.sh` / `version-pins.md` / `android.yml`。

## 一、变更文件清单（8 新增）

| 文件 | 说明 |
|---|---|
| `scripts/pack-go-elf.sh` | 进包接线：`FEIYU_GO_ELF` → `jniLibs/arm64-v8a/` + `extractNativeLibs=true` |
| `scripts/gate-go-v3.sh` | 独立 G7 门禁（7 pass 项 + 2 info），JSON 摘要 |
| `.github/workflows/go-apk.yml` | 出 debug APK + 四证 + 16KB 打包侧 + §7-1 依赖修复 |
| `docs/decisions/ADR-0009.md` | nativeLibraryDir 只读形态决策 |
| `docs/runbooks/FEIYU_GO_WX_EXEC_BLOCKED.md` | W^X exec 阻断 11 段 + Detect 类 |
| `docs/version-pins-go-v3.md` | v3 增量钉值（ELF 事实 / 工具链更正 / 包差异裁决 / 剩余 [U]） |
| `patches/go-android.yml` | **可选**：v2 旁路 CI 的 §7-1 修复版，不计入 v3 验收 |
| `S2-GO-V3-DELIVERY.md` | 本文件 |

**未动**：两棵树所有既有文件；Android 侧 `android.yml`、`scripts/gate.sh`、
`docs/version-pins.md`；Go 独立根整棵；冻结归档（S2-p1-v1 / S2-p2-p5-v1 / Q 组 22 项 / 四源骨架）；
`EXEC-AGENT-PROMPT-S2.md`（已作废，仅追溯）。

## 二、改动说明 + 归因假设

**v2 结论采纳**：`GO_BUILD_EXIT=0` / `ANDROID_BUILD_OK`、ELF 12,154,938 B /
sha `fff9c41e…089a78`、`ELF64 / DYN(PIE) / AArch64 / INTERP=/system/bin/linker64` /
`NEEDED=0` / 4×`p_align=0x10000`、`go version -m` 的 `go1.25.1` 与两条 replace。
**归因**：v2 解决的是"编得出"，v3 要解决的是"进得了包、且能被执行"。

**核心工程判断**：桌面 `embedded_sidecar.rs` 的自释放链在 Android 三重不成立
（PE 无加载器 / 非 Windows 下 `EMBEDDED_BYTES=&[]` / Android 10+ W^X）。
所以 v3 走 `jniLibs` → `nativeLibraryDir`，并强制 `android:extractNativeLibs="true"`
——否则 `.so` 从 `base.apk` 直接映射，根本没有可 `execve` 的文件路径。
`PT_INTERP` + `NEEDED=0` 的纯 Go PIE 由 Android bionic linker64 加载，
不需要 NDK clang / CGO / vendor / 模块代理。

**§7-1 采纳并落地**：干净 runner 缺 `jsdom@26`+`pillow` 会让 G1 红 30 项
（执行端移走 node_modules 实测）。`go-apk.yml` 在 gate 前装齐。
**§7-2 采纳并更正**：设备侧能装 `go1.25.1 linux/arm64`（206），
「必须 CI」不成立；`go-apk.yml` 的 CI 只作**旁路复核**，不宣称唯一构建宿主。
**§7-3 采纳**：Go 工具链解到已有 go1.23.4 的目录会 `mapiterinit redeclared`，
写进 `version-pins-go-v3.md` §3，要求空目录。

**包差异裁决（回执 §8）**：产出端工作区是 **7,523,610 B / `13885160e8dd…98bd0`**
且含 §二b；设备上是 **7,522,900 B / `df92ccf9…012`**、无 §二b。
→ **投递侧未同步**，不是产错。§二b 是**口径澄清文字**（旧件作废 / ADR-runbook 归属 /
commit=N_A 适配 / p_align 归 v2），**无业务与构建实质差异**；
回执实测 G6 8 项、gate 51 项、build 五判据全中已证明。
**v3 不要求重跑 v2**；要统一 hash 另传一次重打包版即可（命令完全一致）。

## 二b、消歧表（两棵树 / 旧件 / 字段）

| 易混点 | 裁定 |
|---|---|
| **两棵树** | Go 独立根（`/root/w/go-base`，负责 `go-src/` 与产 `.so`，G0/G1/G4/G5/G6 那份 `gate.sh`）↔ **Android 侧树**（本包覆盖目标，负责 `gen/android` / 出 APK / 开窗）。**本包只覆盖 Android 侧树** |
| 两份 `gate.sh` | 都不覆盖；v3 用新名 `scripts/gate-go-v3.sh`（G7） |
| 两份 `version-pins.md` | 都不覆盖；v3 用新名 `docs/version-pins-go-v3.md` |
| 两份 workflow | 不动 Android 侧 `android.yml`（Rust 内嵌版那棵）；新增 `go-apk.yml`；`patches/go-android.yml` 是 Go 独立根旁路 CI 的可选修复 |
| `EXEC-AGENT-PROMPT-S2.md` | **整体作废**（Rust 五源轮次历史件），已加顶部标记，不要复制、不要按它跑 39/0 门禁 |
| `ADR-0008` 的 v2 括注 / Consequences | ADR 不可变，不改文件；W^X 归 v3 按本说明 §四，源码前置已解除 |
| 工单 `commit` / `run id` | Go 独立根无 `.git`（v1 回执 §2）；未 push 写 `commit=N_A` / `run id=无 CI run`，push 后才有真值 |
| `p_align` | v2 build.log 已如实贴出；**打包侧** `zipalign -c -P 16` / `check_elf_alignment.sh` 在 v3 单独断言 |

## 三、你要执行的命令

```bash
unzip -q feiyu-android-S2-GO-v3.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/gate-go-v3.sh > gate-g7.json          # 贴 JSON 摘要，0 fail
# 把 v2 产物放到能取到的位置（任选）：
#   FEIYU_GO_ELF=/path/to/S2-GO-v2-artifacts/libmusic-dl-sidecar.so
#   或把 go-android-elf artifact 落到本树/相邻 go-base
FEIYU_GO_ELF=<path> bash scripts/pack-go-elf.sh    # 在 tauri android init 之后跑
# 出包（CI）：push 触发 .github/workflows/go-apk.yml，取 go-apk artifact
# 或本机已有 SDK/NDK 时：npx tauri android build --apk --debug --target aarch64
```

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | `unzip -l` 无顶层目录前缀；8 个新增文件 |
| 2 | G7 | `gate-g7.json` **0 fail**；`pack_wiring` / `wx_no_writable_release` / `ci_deps` / `four_certs` 全 pass |
| 3 | 进包 | `go-elf-pack.log` 有 `ELF_MAGIC=7f454c46`、`JNI_DEST=.../jniLibs/arm64-v8a/libmusic-dl-sidecar.so`、`MANIFEST_PATCHED=extractNativeLibs=true`、`PACK_SUMMARY_OK` |
| 4 | 四证 | `apksigner verify` / `aapt2 dump permissions` / `zipalign -c -P 16` Verification successful / `check_elf_alignment.sh` ALIGNED |
| 5 | 包内形态 | `unzip -l <apk> \| grep lib/arm64-v8a` 见 `libmusic-dl-sidecar.so` |
| 6 | **W^X** | `adb shell ls -l <nativeLibraryDir>/libmusic-dl-sidecar.so`、`adb shell mount \| grep noexec`、直接跑 `--help` 验 execve |
| 7 | **子进程生命周期** | 熄屏 ≥600000ms 不断音；通知/锁屏控件；切应用返回；音频焦点；厂商 ROM 省电不杀 |
| 8 | **7 源复验** | 逐源 HTTP 状态 / 业务 code / 条数 / 耗时；酷狗 `mobilecdn` IPv6 无响应为观察项 |
| 9 | 单变量 | 仅 8 个新增文件；两棵树既有文件 0 行改动；冻结归档未触碰 |

**如实边界**：产出端无 Go 工具链、无 `gen/android`、无真机，
**不含 `.so`、不含 APK、不宣称 execve 通过**；G7 的两项 `info`
（`elf_exec_reality` / `seven_source_replay`）就是留给真机的证据位，`info` 不算 pass。
`skipped`/`info` 均不计入 pass。

我侧自检：`pack-go-elf.sh` 与 `gate-go-v3.sh` `bash -n` 全过；YAML 解析得到单 job `go-apk`；
`gate-go-v3.sh` 在 v3 树上实跑得 **7 pass / 0 fail / 2 info**；
`pack-go-elf.sh` 内无自释放/可写目录 exec 字样（G7-2 静态守卫）。

## 五、下一轮唯一变量

**S2-GO/v4**：`StdCommandRunner` 的 Rust 侧路径接线（`ApplicationInfo.nativeLibraryDir`
经 JNI/Context 传入），把子进程真正指向该 `.so`。
若 v3 的 `execve` 实测失败，按 INV-08 **单列一轮**查 `PT_INTERP` / `ET_DYN` 加载差异，
不在本包里同时改两处。

## 六、坐标

`S2-GO/v3 / L1 / INV-08,INV-10 / G7 (+G0/G1/G4/G5/G6 旁路) / ADR-0008,ADR-0009 / build_id fff9c41e…089a78`
