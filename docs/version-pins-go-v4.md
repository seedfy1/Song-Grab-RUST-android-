# 版本钉选 · S2-GO/v4（只记本轮新增，不动两棵树既有 version-pins）

> 单一事实源：`工单-S2-GO-v3.1-执行端回交.md`。本文件是 v4 增量钉值；
> Go 独立根 `docs/version-pins.md`、Android 侧树 `docs/version-pins.md`、
> `docs/version-pins-go-v3.md`（v3.1 版）**均不覆盖**。

## 1. v3.1 基线（已达成，不再重跑）

| 项 | 值 |
|---|---|
| 包 | `feiyu-android-S2-GO-v3.1.zip` 20,876 B / sha `f2c151a0…1e4`，7 文件 |
| CI | run **53124416129** `go-apk` success / head `c216269800a93cf3555767fc1128e7cd75bb4124`；android-gate run 53124416078 success（S1 三 job 不回归） |
| APK | `app-universal-debug.apk` **71,054,025 B**；artifact `go-apk` id 18395198892（69,514,611 B） |
| 四证 | apksigner（debug keystore 每轮重生成，证书 SHA-256 变化非回归）/ aapt2 permissions / `zipalign -c -P 16` Verification successful / `check_elf_alignment: ALIGNED` |
| 对齐 | `libmusic-dl-sidecar.so` 4×`0x10000`、`libsonggrab_lib.so` 4×`0x4000` |
| 形态 | merged manifest `extractNativeLibs=true` 由 AGP 注入；zip entry `12154938 Defl:N 6409049 47% 93f6292c` |
| 门禁 | G7 **7 pass / 0 fail / 2 info**（本机与 CI 逐字节相同，sha `174b1dcc…3f`）；Android 树 gate 24 项 **16 pass / 5 skipped / 3 info / 0 fail** |
| 幂等 | CI `MANIFEST_ATTR_ALREADY_ABSENT` + `LEGACY_PACKAGING_SET` `patched=1 candidates=3`；本机模拟第 2 跑 `patched=0` |
| ELF | `go1.25.1 -trimpath` / ELF64 ET_DYN PIE / AArch64 / `PT_INTERP=/system/bin/linker64` / NEEDED=0 / 4×0x10000，12,154,938 B |
| 环境 | JDK Temurin 17 / Go 1.25.1 / Node 24 / Python 3.12 / SDK android-36 + build-tools 36.0.0 / NDK 28.2.13676358(r28c) / Rust stable 4 android targets / tauri 2.13.1 / wry 0.58.2 / minSdk 24 / targetSdk 36 |

**遗留命名残留（v4 清理）**：`go-apk.yml` 步骤 9 名仍写
`Gate G7 (v3 form) + Go baseline G0/G1/G4/G5/G6`，实际调用已为 `gate.sh G0 G1 G4 G5`。
v4 只改 step 名文字，不动调用、不新增变量。

## 2. v3 runbook 口径纠正

Android 侧树**确有** `contracts/feiyu.toml` 与 `docs/error-codes.md`（S1/v5 起）。
v3 初稿 `FEIYU_GO_WX_EXEC_BLOCKED.md` 头部「本树无 contracts/feiyu.toml，字典条目由后续收口包登记」
是错的，v4 已改回字典 §3 流程：改 `feiyu.toml` → `gen-contracts.sh` → runbook → G5-5。
`FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED` 由 **v4 收口包**登记，开工包不擅自改契约真相。

## 3. 两个真机阻断其实是一个（v4 关键澄清）

| 回执写法 | 实际 |
|---|---|
| Shizuku 后端 none / 设备无 adb | **根阻断**：没有 adb 通道 |
| 71 MB APK ~10 KB/s 未拉到设备 | **派生问题**：一旦有 adb，`adb install -r <主机路径>` 从主机推送，**根本不需要把 APK 拉进手机** |

可选通道（执行端自定，产出端不代选）：Termux `android-tools` 的 adb / Shizuku 起服务 /
Android 11+ 无线调试 `adb pair`+`adb connect` / 另一台主机 adb 连手机。
`collect-v4-evidence.sh` 在无 adb 时输出 `BLOCKED_ADB_MISSING` 并以 2 退出，不伪造结论。

## 4. v4 唯一变量

`StdCommandRunner` Rust 侧路径接线：`ApplicationInfo.nativeLibraryDir` 经 JNI/Context 传入，
指向 `libmusic-dl-sidecar.so`。**受控例外**：放开 `src-tauri` 内 L1 这一处由执行端在真机侧落地
（Context/JNI 细节需真机事实源，产出端沙盒无 `gen/android`、无真机）。
其余边界不变：不写别的业务代码、不改契约真相、不"顺手修一下"；需新增 crate 依赖先提工单。

硬约束：路径只能来自 nativeLibraryDir（只读可执行挂载），禁止自释放再 exec（W^X）；
`useLegacyPackaging=true` 保持；失败如实返回可分类 Err（INV-10）。

## 5. 剩余 [U]（真机开窗验收才消）

| [U] | 证据 |
|---|---|
| `execve --help` 真实输出 | `EXECVE_REALITY=PASS/FAIL` + `ls -l` 权限位 + `mount\|grep noexec` |
| 7 源联网复验 | HTTP 状态 / 业务 code / 条数 / 耗时；酷狗 `mobilecdn` IPv6 无响应为观察项 |
| 子进程生命周期 6 条 | 熄屏 ≥600000ms 不断音、通知/锁屏控件、切应用返回、厂商 ROM 省电、通知点击恢复、旋转/字体缩放重建 |
| `StdCommandRunner` 接线 diff | 只列 `src-tauri` 内 L1 那一处 + 路径来源 |
| 字典登记 | `FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED` 由 v4 收口包按 §3 流程补 |

## 6. 门禁口径

`bash scripts/gate-go-v4.sh > gate-g8.json` → 开工时 **5 pass / 0 fail / 5 info**（10 项：5 形态断言 pass，2 接线守卫 + 3 真机证据位 info）；
接线 diff 落地后 `wiring_present` / `wiring_no_writable_release` 由 info 自动转 pass → **7 pass / 0 fail / 3 info**。
G8 三个 info（execve_reality / seven_source_replay / window_acceptance）永远只留真机给证据，
`info` 不算 pass。G7、Android 树 `gate.sh G0 G1 G4 G5` 与 v3.1 完全一致，不重跑出包。
