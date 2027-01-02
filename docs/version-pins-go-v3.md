# 版本钉选 · S2-GO/v3（只记本轮新增，不动两棵树既有 version-pins）

> 单一事实源：`工单-S2-GO-v2-执行端回交.md`。本文件是 v3 增量钉值，
> Go 独立根的 `docs/version-pins.md`、Android 侧树的 `docs/version-pins.md` **均不覆盖**。

## 1. v2 产出的 ELF（本轮唯一输入，事实不重算）

| 项 | 值 |
|---|---|
| 文件 | `libmusic-dl-sidecar.so` |
| 大小 / sha256 | **12,154,938 B**（`ELF_SIZE=12154938`）/ `fff9c41e8957551f9cf9174a86bd7951ef352acadc55ef7b32c08c055e089a78` |
| `ELF_MAGIC` | `7f454c46`；`Class: ELF64` |
| Type / Machine | `DYN (Position-Independent Executable)` / `AArch64` |
| `INTERP` | `/system/bin/linker64`（Android bionic） |
| `readelf -d` | **NEEDED=0**（纯 Go 无外部动态依赖） |
| LOAD `p_align` | **4 个 LOAD 全 0x10000（64 KB）** ≥16 KB 页 |
| `go version -m` | `go1.25.1` / `songgrab/music-dl-sidecar/cmd/music-dl-sidecar` / `CGO_ENABLED=0` / `GOOS=android GOARCH=arm64` / `-trimpath=true` |
| 其他 | `GNU_STACK RW`、`.note.go.buildid` 存在 |
| 构建宿主 | `go1.25.1 linux/arm64`（HONOR MAA-AN10 / Android 17 proot）；**未走 CI** |

`p_align` 只作事实陈述，不硬断言；打包侧 `zipalign -c -P 16` / `check_elf_alignment.sh` 是独立一件事。

## 2. v2 门禁事实（执行端）

`gate.sh G0 G1 G4 G5 G6` → **51 项 / 43 pass / 0 fail / 8 skipped+info / exit 0**；
`build-go-android.sh` 五判据全中 + `ANDROID_BUILD_OK`。
门禁基线 **equivalence 38/0**、27 个 Python 套件 + 2 判据（不是 39/0 + 14/14 + 19/19）。

## 3. 工具链口径更正（采纳回执 §7-2）

「必须 CI」**不成立**：设备侧 `https://dl.google.com/go/go1.25.1.linux-arm64.tar.gz`
返回 206（57,161,194 B 可下），`goproxy.cn` 同版本 toolchain 也 206。
v2 就是本机 `go1.25.1 linux/arm64` 走方案 C 离线构建成功的，CI 只作旁路复核。
产出端沙盒仍取不到 Go 工具链（全 403），不伪造编译结论。
**踩坑**：把 go1.25.1 解到已有 go1.23.4 的目录会残留 `runtime/map.go:877 mapiterinit redeclared`；
必须解到空目录。

## 4. CI 依赖（§7-1 修复）

干净 `ubuntu-latest` 有 node / python，但**没有 `jsdom`、没有 `Pillow`** →
`tests/test_desktop_behavior.py` 30 项失败（执行端移走 node_modules 实测，移回恢复全绿）。
`go-apk.yml` 在 gate 前装：`npm i jsdom@26 --no-save` + `pip install --break-system-packages pillow`。
Go 独立根的 `go-android.yml` 同样有此缺陷，本轮**不动**（避免跨树多变量），
可选补丁见 `patches/go-android.yml`，仅旁路复核时用。

## 5. v3 进包形态

| 项 | 值 |
|---|---|
| 进包路径 | `lib/arm64-v8a/libmusic-dl-sidecar.so`（源码树 `jniLibs/arm64-v8a/`） |
| Manifest | **不写** `android:extractNativeLibs` 显式属性（AGP 拒绝，见 §8） |
| 构建脚本 | `android { packaging { jniLibs { useLegacyPackaging = true } } }`（**必需**；AGP 由它向 merged manifest 注入 `extractNativeLibs=true`，zip entry 为 `Defl:N` 而非 stored） |
| 落点 | 包管理器解到只读可执行 `nativeLibraryDir` |
| 禁止 | 应用可写目录释放再 exec（Android 10+ W^X）；manifest 显式 extractNativeLibs |
| JDK / SDK / NDK | 17 / Platform 36 + Build-Tools 36.0.0 + platform-tools / NDK r28（由 `sdkmanager --list` 倒推，不手写补丁号） |
| minSdk / targetSdk | 24 / 36 |
| Go | 1.25.1（`actions/setup-go@v5`） |

## 6. 剩余 [U]（v3 真机验收才能消）

| [U] | 说明 |
|---|---|
| `nativeLibraryDir` 下 `.so` 实际权限位与 `execve` 结果 | `adb shell ls -l` + `mount\|grep noexec` + 直接跑 `--help` |
| `StdCommandRunner` 指向 nativeLibraryDir 的 Rust 侧路径接线 | 需 JNI/Context 拿 `ApplicationInfo.nativeLibraryDir`，产出端不臆造 |
| 独立子进程存活 | 熄屏 ≥600000ms 不断音、省电策略、前台服务、通知/锁屏控件 |
| 7 源联网复验 | HTTP 状态 / 业务 code / 条数 / 耗时；酷狗 `mobilecdn` IPv6 无响应为观察项 |
| 打包侧 16KB | `zipalign -c -P 16`、`check_elf_alignment.sh` |
| targetSdk 36 vs 37、Gradle/AGP/Kotlin | Android 侧树的事，沿用现网 9.9.2 / 9.5.2 / 2.2.10 |

## 7. 包差异裁决（回执 §8）

产出端工作区的 `feiyu-android-S2-GO-v2.zip` = **7,523,610 B / `13885160e8dd…98bd0`**，
含 `S2-GO-V2-DELIVERY.md` §二b；执行端设备上是 **7,522,900 B / `df92ccf9…012`**、无 §二b。
→ **投递侧未同步**，不是产错。§二b 是**口径澄清文字**（旧件作废、ADR/runbook 归属、
commit=N_A 适配、p_align 归 v2），**无业务/构建实质差异**，
回执实测 G6 8 项 / gate 51 项 / build 全中已证明。
v3 不要求执行端重跑 v2；若要统一 hash，另传一次重打包版即可（命令完全一致）。

## 8. v3.1 收口（AGP 结论 + 执行端 3 改动）

| 项 | 裁决 |
|---|---|
| 首跑 run **53109265021** / head `7dd61bfe9f` | FAILED：`:app:packageUniversalDebug` 报 `android:extractNativeLibs is set to "true" in AndroidManifest.xml. Avoid setting ... explicitly ..., and instead set android.packagingOptions.jniLibs.useLegacyPackaging to true in the build script.` |
| 重跑 run **53109900937** / head `5031512542` | SUCCESS（执行端用 `exec-legacy-packaging.sh` 兜底）；APK `app-universal-debug.apk` 71,054,025 B，artifact `go-apk` id 18389961652 |
| `pack-go-elf.sh` | v3.1 收敛：删 manifest 显式属性 + 幂等写 `useLegacyPackaging = true`，合并执行端脚本，不留两份接线 |
| `go-apk.yml` | 收编 4 个 android target（否则 G0 3 项 fail）、gate 层名改 `G0 G1 G4 G5`（Android 树 gate.sh 无 G6）、merged manifest + `unzip -lv` zip entry 取证 |
| `check_elf_alignment.sh` | **v3 包真缺陷**：yml 引用但包内无文件；收编执行端按 AOSP 口径的实现 |
| `gate-go-v3.sh` | `pack_wiring` 改查 `useLegacyPackaging`；`ci_deps` 增 4 targets/无 G6 防回退；`four_certs` 增脚本落盘守卫 |

v3 门禁事实（不变）：G7 **7 pass / 0 fail / 2 info**；Android 树 gate
**16 pass / 5 skipped / 3 info / 0 fail**；`zipalign -c -P 16` Verification successful；
`check_elf_alignment: ALIGNED`（`libmusic-dl-sidecar.so` 4×0x10000，
`libsonggrab_lib.so` 4×0x4000）；merged manifest `extractNativeLibs=true` 由 aapt2 dump xmltree 证实；
zip entry `12154938 Defl:N 6409049 47%` → legacy 打包（安装时解到 nativeLibraryDir）。

**真机阻断（v3 遗留）**：Shizuku 后端 none、设备无 adb 二进制 →
`execve --help`、`ls -l nativeLibraryDir`、`mount|grep noexec`、7 源复验全未执行；
70 MB APK 手机网 ~10 KB/s 未拉到设备。归 **v4 开窗验收**的 info 位补证。

