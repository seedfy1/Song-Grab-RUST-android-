# 版本钉选 · S2-GO/v5（收口增量，不动既有 version-pins）

> 事实源：`工单-S2-GO-v4-执行端回交.md` + `window-acceptance.md`。
> Go 独立根 `docs/version-pins.md`、Android 侧树 `docs/version-pins.md`、
> `docs/version-pins-go-v3.md`、`docs/version-pins-go-v4.md` **均不覆盖**。

## 1. v4 基线（已达成）

| 项 | 值 |
|---|---|
| 接线 | commit `4ad8c7b71e4b7e90cb7cc7f4386e576fb612ae42`（parent `c216269800…`），`embedded_sidecar.rs` net +53 −1，经 JNI/Context 读 `ApplicationInfo.nativeLibraryDir` |
| CI | `go-apk` run **53128014646** success（artifact 18395699936，69,515,329 B）；`android-gate` 53128014741 success |
| APK | `app-universal-debug.apk` **71,056,813 B**，sha256 `ee479c7aaf2…8393f52ec5` |
| 门禁 | G8 **7 pass / 0 fail / 3 info**；`gate.sh G0 G1 G4 G5` 24 项 **16 pass / 0 fail / 8 skipped+info**（本机与 CI 同） |
| 四证 | apksigner SHA-256 `3a3899c36dc…` / aapt2 INTERNET+ACCESS_LOCAL_NETWORK / `zipalign -c -P 16` Verification successful / `check_elf_alignment: ALIGNED` |
| 形态 | merged manifest `extractNativeLibs=true`；zip entry `12154938 Defl:N 6409049 47%`；两个 `.so` 的 LOAD 分别 4×0x10000 / 4×0x4000 |
| 设备 | HONOR MAA-AN10 / Android 17 (SDK 37) / arm64-v8a / WebView 151.0.7922.199；无线调试 `adb pair 192.168.31.214:41849` → `adb connect 192.168.31.214:39711` |

## 2. **EXECVE_REALITY=PASS**（v4 真机硬证据，本表固化 G8 info 位出处）

```
PM_PATH=/data/app/~~0Wp6he7lt_LAGgYIVNvrjw==/com.songgrab.app-RfyOpfdgDPOCjzkzR5VjWg==/base.apk
NATIVE_LIB_DIR=.../lib/arm64
ls -l: -rwxr-xr-x 1 system system 12154938 .../lib/arm64/libmusic-dl-sidecar.so
mount /data: /dev/block/dm-28 on /data type f2fs (rw,...,nosuid,nodev,...)   ← 无 noexec
EXECVE_EXIT=2  (--help 被当命令、退 2，但输出 {"ok":false,...,"code":"usage"} 真实 JSON 信封)
sources 命令 exit 0 输出 {"ok":true,"command":"sources","data":{"protocol":1,...,"sources":[bilibili,joox,kugou,kuwo,migu,netease,qq]}}
```
结论：`ET_DYN` + `PT_INTERP=/system/bin/linker64` 加载无问题，**不再查 PIE/shared-object 差异**。
v4 脚本以「`--help` 退 0」判 FAIL 属**判据不适用**，v5 已改 `sources` 退 0 且输出 `"ok":true`。

## 3. 7 源 DNS 全失败（v5 唯一变量的根因）

`CGO_ENABLED=0` 纯 Go 解析器在 Android **无 `/etc/resolv.conf`**（`ls -l` → No such file），
回落 `[::1]:53` → `connection refused`；`run-as com.songgrab.app` 同结果（排除权限）。
命令：`$NATIVE_LIB_DIR/libmusic-dl-sidecar.so search --source <s> --keyword hello --limit 3`。

| 源 | 业务码 | 耗时 | 现象 |
|---|---|---|---|
| bilibili | generic | 81ms | lookup api.bilibili.com on [::1]:53 refused |
| joox | generic | 109ms | lookup cache.api.joox.com refused |
| kugou | generic | 122ms | lookup songsearch.kugou.com refused |
| kuwo | restricted(exit 5) | 134ms | lookup www.kuwo.cn refused |
| migu | generic | 133ms | lookup pd.musicapp.migu.cn refused |
| netease | generic | 108ms | lookup interface3.music.163.com refused |
| qq | generic | 387ms | lookup u.y.qq.com refused |

全部**未达 HTTP 层**、条数 0。原始输出 `v4-evidence/seven-source.txt`。
酷狗 `mobilecdn` IPv6 观察项本轮被 DNS 根因覆盖，不单列。

## 4. 修复口径（v5 唯一变量）

`CGO_ENABLED=1` + NDK r28c clang（`aarch64-linux-android24-clang`）重编，
让 Go `net` 走 cgo `getaddrinfo`（bionic/netd）。本地 replace + `GOPROXY=off` 不变。
判据（真机）：`search --source bilibili --keyword hello --limit 3` → `ok:true` 且条数 >0；
`readelf -d` 见 bionic NEEDED；`go version -m` 见 `CGO_ENABLED=1`；7 源表补齐。
**备选不混进 v5**：Go 侧 `net.DefaultResolver` 自配 DNS（改上游源码），单列一轮。

## 5. 生产装配现状（v6 才动）

`src-tauri/src/lib.rs:85-91` 与 `src-tauri/src/l5/commands.rs:674-677` 仍是
`InProcessRunner::default()`；`ensure_program()` 返回的 nativeLibraryDir 路径被忽略。
→ **Go ELF 已进包、可 execve、可输出 JSON，但业务未走它**；
App 内「试搜」有结果来自 Rust 进程内实现（bionic/libc 解析），别误判为 Go ELF 可用。
三 tag `FeiyuCore/FeiyuBridge/FeiyuPlayback` 实测 0 行输出（`src-tauri` 无生产埋点），
G5-6 的「三 tag 实际有输出」本包不可能满足，留 v6 埋点。

## 6. 开窗验收（v4 回填，[U] 部分消）

| # | 结果 |
|---|---|
| 3 切应用返回 | **过**（home → am start，UI 正常，截图 app-return.png） |
| 6 旋转/字体缩放重建 | **过**（user_rotation 1 / font_scale 1.3 正常，已复位） |
| 1/2/4/5 | **N/A**（无播放层、无通知通道，S3 才做；旁证切后台 pid 23388 保持） |

HONOR 默认 AP LOG 关闭，已用 `*#*#2846579#*#*` → 工程菜单打开，
`-b main -b system -b crash -d -v threadtime` 得 10,868 行可读、无 FATAL。

## 7. 剩余 [U]

| [U] | 归属 |
|---|---|
| cgo ELF 真机 7 源 `ok:true` + 四列数据 | **v5 验收**（本轮） |
| `InProcessRunner`→`StdCommandRunner` 切换 | v6 |
| 三 tag 生产埋点 / G5-6 | v6 |
| 熄屏 ≥600000ms 不断音、通知锁屏控件等 4 条 | S3 播放层 |
| `ensure_program()` 是否真取到 nativeLibraryDir（无直接日志） | v6 加诊断日志 |

## 8. 门禁口径

`bash scripts/gate-go-v5.sh > gate-g9.json` → **6 pass / 0 fail / 3 info**（9 项）。
G8 仍 7/0/3、G7 7/0/2、Android 树 `gate.sh G0 G1 G4 G5` 16/0/8，均不重跑出包。
`info` 不算 pass；`skipped`/`info` 均不计入 pass。
