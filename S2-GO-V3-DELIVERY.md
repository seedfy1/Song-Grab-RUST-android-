# S2-GO/v3.1 收口说明（四件套 · 文件名沿用 `S2-GO-V3-DELIVERY.md`）

> 轮次 **S2-GO/v3.1**：唯一变量 = **收编 v3 回执 §8 的 AGP 结论 + 裁决 §9 执行端 3 改动**。
> 覆盖目标：**Android 侧树根**（`/root/w/gh`）。`unzip -q feiyu-android-S2-GO-v3.1.zip -d <Android 侧树根>/`。
> 内容**直接位于包根**，无顶层目录前缀。**不新增 md 文件名**：本文件覆盖 v3 同名交付说明。

## 一、变更文件清单（7 文件：6 覆盖 + 1 新增）

| 文件 | 类别 | 说明 |
|---|---|---|
| `scripts/pack-go-elf.sh` | 覆盖 | 删 manifest 显式属性；幂等写 `useLegacyPackaging = true`；合并执行端 `exec-legacy-packaging.sh` |
| `scripts/gate-go-v3.sh` | 覆盖 | `pack_wiring` 改查 `useLegacyPackaging`；`ci_deps` 增 4 targets/无 G6；`four_certs` 增落盘守卫 |
| `scripts/check_elf_alignment.sh` | **新增** | 收编执行端 AOSP 口径实现，补 v3 包「yml 引用但文件缺失」真缺陷 |
| `.github/workflows/go-apk.yml` | 覆盖 | 4 个 android target；gate 层名去 G6；merged manifest + `unzip -lv` zip entry 取证 |
| `docs/version-pins-go-v3.md` | 覆盖 | §5 进包形态改 AGP 等价写法；新增 §8 v3.1 收口裁决 |
| `docs/runbooks/FEIYU_GO_WX_EXEC_BLOCKED.md` | 覆盖 | §6 Mitigation 改 AGP 写法；§9 后附首跑失败原句 |
| `S2-GO-V3-DELIVERY.md` | 覆盖 | 本文件 |

**未动**：`docs/decisions/ADR-0009.md`（ADR 不可变，措辞保留，机制按本说明）、
`patches/go-android.yml`、两棵树各自的 `gate.sh` / `version-pins.md`、Android 侧 `android.yml`、
Go 独立根整棵、业务代码、契约真相、冻结归档（S2-p1-v1 / S2-p2-p5-v1 / Q 组 22 项 / 四源骨架）。

## 二、改动说明 + 归因假设

**v3 回执结论全部采纳**：run **53109900937** SUCCESS、APK 71,054,025 B、四证全过、
`zipalign -c -P 16` Verification successful、`check_elf_alignment: ALIGNED`、
merged manifest `extractNativeLibs=true`（AGP 注入）、
zip entry `12154938 Defl:N 6409049 47%`（legacy 打包，安装时解到 nativeLibraryDir）、
G7 7 pass/0 fail/2 info、Android 树 gate 16 pass/5 skipped/3 info/0 fail、
`android-gate` S1 三 job 不回归。

**§8 首跑失败归因（我认的账）**：run 53109265021 的 AGP 原句证明
「manifest 显式 `android:extractNativeLibs="true"`」在 Gradle 9.9.2 / AGP 模板版被拒绝。
**不是 Go ELF 的问题**（ELF 形态、jniLibs 落位、p_align 全过）。
v3 的 `pack-go-elf.sh` 写法确实要收敛，否则每次都得执行端兜。

**§9 三个执行端改动，全部收编，逐条裁决**：
1. `dtolnay/rust-toolchain` 装 **4 个 target** → 收编（否则 G0 3 项 fail）。
2. `go-apk.yml` gate 层名 `G0 G1 G4 G5 G6` → **`G0 G1 G4 G5`** → 收编（Android 树 gate.sh 无 G6，会 `unknown fail`）。
3. `scripts/check_elf_alignment.sh` → 收编。这是 **v3 包的真缺陷**：yml 引用了它但包里没有；
   执行端按 AOSP 口径（`readelf -lW` 查每个 `.so` 的 LOAD `p_align` ≥16KB 且为 16KB 倍数）实现，
   在 S1/v5 APK 上冒烟得 `0x4000 → ALIGNED`，本包原样收进并加 `four_certs` 落盘守卫防复发。

`exec-legacy-packaging.sh` **不单独收编**：其职责合并进 `pack-go-elf.sh`，
不留两份接线；覆盖 `go-apk.yml` 后执行端加的那一步自然消失。

**ADR-0009 的处理**：它 Decision 第 1 条写「`<application>` 必须带显式属性」，
机制已被 AGP 否定，但 **ADR 不可变纪律：不改文件、不新建替代 ADR**。
以本说明 §四与 `version-pins-go-v3.md` §8 为当前机制口径，消歧表登记。

## 二b、消歧表（两棵树 / 旧件 / 字段）

| 易混点 | 裁定 |
|---|---|
| **两棵树** | Go 独立根（`/root/w/go-base`，`go-src/` 与产 `.so`，G0/G1/G4/G5/G6 那份 gate.sh）↔ **Android 侧树**（本包覆盖目标，`gen/android` / 出 APK / 开窗）。本包**只覆盖 Android 侧树** |
| 两份 `gate.sh` | 都不覆盖；v3.1 仍用 `scripts/gate-go-v3.sh`（G7） |
| 两份 `version-pins.md` | 都不覆盖；增量记在 `docs/version-pins-go-v3.md` |
| `check_elf_alignment.sh` | v3.1 起**在包内**；yml 守卫 `[ -f ]` 会真跑而非记 MISSING |
| `extractNativeLibs` 出现位置 | 构建脚本 `useLegacyPackaging` → AGP 注入 merged manifest；**源码树 manifest 里不应再有显式属性** |
| `EXEC-AGENT-PROMPT-S2.md` | **整体作废**（Rust 五源轮次历史件），已加顶部标记，不要复制、不要按它跑 39/0 门禁 |
| v2 包 sha | 产出端 **7,523,610 B / `13885160e8dd…98bd0`**（含 §二b）；设备侧 **7,522,900 B / `df92ccf9…012`** → 投递未同步，§二b 仅澄清文字、无实质差异，不要求重跑 v2 |
| 工单 `commit` / `run id` | Go 独立根无 `.git`；未 push 写 `commit=N_A` / `run id=无 CI run` |

## 三、你要执行的命令

```bash
unzip -q feiyu-android-S2-GO-v3.1.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/gate-go-v3.sh > gate-g7.json        # 贴 JSON 摘要，0 fail
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
# push 触发 go-apk.yml，取 go-apk artifact
# 本机验 ELF 对齐：bash scripts/check_elf_alignment.sh <apk>
```

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | `unzip -l` 无顶层前缀；7 文件；无 `exec-legacy-packaging.sh` |
| 2 | G7 | `gate-g7.json` **0 fail**，仍 7 pass + 2 info；`pack_wiring` 显示 `useLegacyPackaging=true` |
| 3 | 门禁防回退 | `ci_deps` 含 4 targets / 无 G6；`four_certs` 确认 `check_elf_alignment.sh` 落盘 |
| 4 | 一次过 | CI 首跑不再出现 `extractNativeLibs is set to "true"` 的 `:app:packageUniversalDebug` 失败 |
| 5 | 四证 | `apksigner verify` / `aapt2 dump permissions` / `zipalign -c -P 16` Verification successful / `check_elf_alignment: ALIGNED` |
| 6 | 形态证据 | merged manifest `extractNativeLibs=true`；`unzip -lv` 见 `Defl:N`；`unzip -l` 见 `lib/arm64-v8a/libmusic-dl-sidecar.so` |
| 7 | 单变量 | 仅 7 文件变化；两棵树既有文件、业务代码、冻结归档 0 行改动 |

**如实边界**：产出端无 Go 工具链、无 `gen/android`、无真机，
**不含 `.so`、不含 APK、不宣称 execve 通过**；G7 的两个 `info`
（`elf_exec_reality` / `seven_source_replay`）仍是真机证据位，`info` 不算 pass。
`skipped`/`info` 均不计入 pass。

我侧自检：3 个 `.sh` `bash -n` 全过；YAML 解析得到单 job `go-apk`；
完整验证树（v3 树 + v3.1 覆盖）`gate-go-v3.sh` 实跑 **7 pass / 0 fail / 2 info**；
`pack-go-elf.sh` 内无自释放/可写目录 exec 字样。

## 五、下一轮唯一变量

**S2-GO/v4 = `StdCommandRunner` Rust 侧 nativeLibraryDir 路径接线**
（`ApplicationInfo.nativeLibraryDir` 经 JNI/Context 传入）+ 真机开窗验收。
开工前需先解 Shizuku/adb 与 70 MB APK 拉取两个 v3 遗留阻断。
若 v4 的 `execve` 实测失败 → 单列一轮查 `PT_INTERP=/system/bin/linker64` 与
`ET_DYN` 加载差异（runbook §9），不在本轮同时改两处。

## 六、坐标

`S2-GO/v3.1 / L1 / INV-08,INV-10 / G7 (+Android 树 G0/G1/G4/G5) / ADR-0008,ADR-0009 / build_id fff9c41e…089a78`
