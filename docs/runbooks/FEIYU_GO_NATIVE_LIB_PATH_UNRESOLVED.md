# FEIYU_GO_NATIVE_LIB_PATH_UNRESOLVED

> S2-GO/v4 runbook（11 段 + Detect 类）。错误码字典条目由**收口包**按
> `docs/error-codes.md` §3 流程登记：改 `contracts/feiyu.toml` → `gen-contracts.sh` →
> 本 runbook → G5-5 通过。开工包不擅自改契约真相。

1. **Metadata**：severity=error / 层=L1 / S2-GO/v4 / INV-08,INV-10 / ADR-0008,ADR-0009 / G8-1,G8-2,G8-8
2. **Summary**：`StdCommandRunner` 要 exec 的 Go 后端是
   `nativeLibraryDir/libmusic-dl-sidecar.so`（v2 ELF，12,154,938 B，PIE + `/system/bin/linker64`，NEEDED=0）。
   桌面走 `embedded_sidecar.rs` 的 `ensure_program()` + `release_path(app_root())` 自释放到程序目录；
   Android 侧该链三重不成立（PE 无加载器 / 非 Windows 下 `EMBEDDED_BYTES=&[]` / W^X）。
   路径未从 `ApplicationInfo.nativeLibraryDir` 经 JNI/Context 取得时，子进程启动必然失败。
3. **Impact**：7 源搜索全部表现为「搜索失败：sidecar」或子进程启动失败；
   前端 `nativeAudio.ts` 唯一遥控器不受影响，但后端能力不可用。
4. **Prerequisites**：v3.1 收口包已覆盖（run 53124416129 success）、
   `useLegacyPackaging=true` 已注入 merged manifest、`zipalign -c -P 16` 与 `check_elf_alignment: ALIGNED` 已过、
   71,054,025 B APK 已产出、**adb 通道可用**（v3.1 遗留阻断）。
5. **Triage（按顺序取证）**：
   - `adb shell pm path com.songgrab.app` → 反推 `APP_BASE`，得 `nativeLibraryDir`
   - `adb shell ls -l $LIBDIR/libmusic-dl-sidecar.so` → 权限位与属主
   - `adb shell mount | grep -E ' /data |noexec'` → 确认应用可写目录 noexec、nativeLibraryDir 不在其中
   - `adb shell $LIBDIR/libmusic-dl-sidecar.so --help` → **唯一硬证据**，看是 EACCES 还是真实输出
   - `adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d` 与 `-b main -b system -b crash`
   - `scripts/collect-v4-evidence.sh <apk>` 把以上固化为结构化证据
6. **Mitigation（ADR-0009 / v4 接线）**：
   - Rust 侧路径只能来自 `ApplicationInfo.nativeLibraryDir`（经 JNI/Context），
     指向 `libmusic-dl-sidecar.so`；**不复用桌面自释放链**、不写 `getFilesDir/getCacheDir`
   - `useLegacyPackaging = true` 保持（AGP 注入 `extractNativeLibs=true`，zip entry Defl:N，安装时解到只读可执行目录）
   - 失败如实返回可分类 `Err`（INV-10 不伪造歌曲/歌单），由字典登记本码
7. **Verification**：`EXECVE_REALITY=PASS` + `ls -l` 权限位 + 无 noexec 行 +
   7 源逐源 HTTP/业务码/条数/耗时（酷狗 `mobilecdn` IPv6 无响应为观察项）+ 6 条开窗盲区。
   门禁侧 `G8 wiring_present` / `wiring_no_writable_release` 由 info 转 pass。
8. **Rollback**：关 feature flag 回到 Rust 内嵌版冻结归档（S2-p1-v1 / S2-p2-p5-v1）；
   `nativeAudio.ts` 保证回退不波及前端。不删已进包的 `.so`，避免两形态混搭。
9. **Escalation**：`execve --help` 仍失败 → **单列一轮**查
   `PT_INTERP=/system/bin/linker64` 与 `ET_DYN` 被当 shared object 而非 PIE 的加载差异、
   Android 17 linker 限制、`run-as` / SELinux 上下文；不靠猜改业务代码。
10. **Related**：`docs/decisions/ADR-0009.md`、`FEIYU_GO_WX_EXEC_BLOCKED.md`（形态分工不同不要混用）、
    `scripts/collect-v4-evidence.sh`、`scripts/gate-go-v4.sh`（G8）、`docs/version-pins-go-v4.md`、
    `scripts/pack-go-elf.sh`（v3.1 收敛版）、`docs/error-codes.md` §3。
11. **Changelog**：S2-GO/v4 登记；状态 ⚠️ 待真机 execve 证据与收口包字典登记，拿到后更新。

## Detect 类行动项
G8-1/2 把「接线是否出现 + 是否含自释放字样」变成静态机器检查（未写时 info、写了自动转 pass）；
G8-8/9/10 把 execve、7 源复验、开窗 6 条固定为 `info`，防止把计划当交付；
`collect-v4-evidence.sh` 无 adb 时输出 `BLOCKED_ADB_MISSING` 并退出 2，绝不伪造 execve 结论。
