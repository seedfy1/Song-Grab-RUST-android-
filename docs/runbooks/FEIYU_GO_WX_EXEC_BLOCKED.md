# FEIYU_GO_WX_EXEC_BLOCKED

> v3.1/v4 口径修正：Android 侧树**确有** `contracts/feiyu.toml` 与 `docs/error-codes.md`
> （S1/v5 起就在树内）；v3 初稿写「本树无 contracts/feiyu.toml」是错的，已更正。
> 新增错误码按字典 §3 流程：改 `contracts/feiyu.toml` → `gen-contracts.sh` → runbook → G5-5。
> 本 runbook 管 W^X 形态；v4 接线路径的码见 `FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED.md`。

1. **Metadata**：severity=error / 层=L1 / S2-GO/v3 / INV-08,INV-10 / ADR-0009 / G7-2,G7-8
2. **Summary**：Go 后端要作为独立子进程被 `StdCommandRunner` 执行。
   桌面形态是 `include_bytes!` → `ensure_at()` 自释放到程序目录 → exec；
   Android 10+ 对应用可写数据目录挂 `noexec`，`execve` 返回 `EACCES`/`Permission denied`。
   即使把 ELF 复制过去也会失败，且 Play 政策禁止动态执行应用可写目录下代码。
3. **Impact**：7 源搜索全部表现为「搜索失败：sidecar」或子进程启动失败；
   前端 `nativeAudio.ts` 不受影响（唯一遥控器隔离），但后端五源能力不可用。
4. **Prerequisites**：v2 的 `libmusic-dl-sidecar.so`（12,154,938 B / sha `fff9c41e…089a78`）、
   `gen/android` 已 init、`pack-go-elf.sh` 跑过、`extractNativeLibs=true` 已 patch、真机 adb。
5. **Triage（按顺序取证，别猜）**：
   - `adb shell ls -l <nativeLibraryDir>/libmusic-dl-sidecar.so` → 看权限位与所在分区
   - `adb shell mount | grep -i noexec` → 确认应用可写目录挂了 noexec，而 nativeLibraryDir 没有
   - `adb shell <nativeLibraryDir>/libmusic-dl-sidecar.so --help` → 直接验 execve 是否成立
   - `adb logcat -b main -b system -b crash -d -v threadtime | grep -iE 'sidecar|linker64|EACCES'`
   - `unzip -l <apk> | grep lib/arm64-v8a` → 确认 `.so` 确实以 uncompressed native lib 形态在包内
6. **Mitigation（对应 ADR-0009）**：
   - 只走 `jniLibs/arm64-v8a/` → 包管理器解到 `nativeLibraryDir`（只读、可执行挂载）
   - **不要**在 `AndroidManifest.xml` 写显式 `android:extractNativeLibs="true"`
     （AGP 在 `:app:packageUniversalDebug` 直接拒绝，见 §9 首跑证据）；
     等价写法是 `android { packaging { jniLibs { useLegacyPackaging = true } } }`，
     由 AGP 自己向 merged manifest 注入该属性，zip entry 为 `Defl:N` 而非 stored
   - Rust 侧路径接线指向 `ApplicationInfo.nativeLibraryDir`，**不要**复用桌面自释放链
   - 禁止把 `.so` 复制/释放到应用可写目录后再 exec
7. **Verification**：`zipalign -c -P 16 -v 4 <apk>` Verification successful；
   `check_elf_alignment.sh <apk>` ALIGNED；`apksigner verify --print-certs` 通过；
   7 源逐一真实搜索贴 HTTP 状态 / 业务 code / 条数 / 耗时。
8. **Rollback**：关 feature flag 回到 Rust 内嵌版冻结归档（S2-p1-v1 / S2-p2-p5-v1）；
   `nativeAudio.ts` 保证回退不波及前端。不删已进包的 `.so`，避免两形态混搭。
9. **Escalation**：`execve` 在 nativeLibraryDir 仍失败 → 单列一轮工单，
   查 `PT_INTERP=/system/bin/linker64` 与 Android 17 的 linker 限制、
   `ET_DYN` 被当作 shared object 而非 PIE 的加载差异；不靠猜改业务代码。
   酷狗 `mobilecdn.kugou.com` IPv6 无响应 → 转开窗验收观察项（version-pins §5）。
10. **Related**：`docs/decisions/ADR-0009.md`、`scripts/pack-go-elf.sh`（v3.1 已收敛）、
    `scripts/check_elf_alignment.sh`、
    `scripts/gate-go-v3.sh` 的 G7-2 / G7-8、`docs/version-pins-go-v3.md`、`docs/version-pins-go-v4.md`、
    `FEIYU_GO_PE_HOST_MISMATCH.md`（v1 的 PE 阻断，形态不同不要混用）。
11. **Changelog**：S2-GO/v3 登记；S2-GO/v3.1 更新 §6/§10（AGP 官方等价写法 +
    check_elf_alignment.sh 落盘）；状态 ⚠️ 待真机 exec 证据，拿到后更新。

## 首跑失败事实（run 53109265021，非本码阻断）
`android:extractNativeLibs is set to "true" in AndroidManifest.xml.
Avoid setting android:extractNativeLibs="true" explicitly in AndroidManifest.xml,
and instead set android.packagingOptions.jniLibs.useLegacyPackaging to true in the build script.`
证据：`S2-GO-v3-artifacts/agp-extractNativeLibs-fail-excerpt.txt`。
这与 W^X 本身无关（ELF 形态、jniLibs 落位、p_align 全过），是 **AGP 打包配置的写法**；
v3.1 的 `pack-go-elf.sh` 已按官方写法收敛。

## Detect 类行动项
G7-2 把「脚本内出现自释放/可写目录 exec 字样」变成静态机器检查；
G7-8 明写 `execve nativeLibraryDir` 只能真机给证据并标 `info`，防止把计划当交付；
`go-apk.yml` 把 `unzip -l | grep lib/arm64-v8a` 与 `zipalign -c -P 16` 落成 CI 产物证据。
