# FEIYU_TOOLCHAIN_NDK_AR_MISSING

1. **Metadata**：owner=构建侧 / severity=error / 层=G0 / 关联 `R-01`、`DR-03` / `ADR-0006`
2. **Summary**：Android 交叉编译找不到 NDK 工具链（`llvm-ar` 或 `aarch64-linux-android*-clang`），`ring` 的 C/汇编编译中断。**报错名保留为字典 code，但含义覆盖同一条接线上的两个缺口**：产出端首轮先报 `-ar`，执行端 aarch64 宿主装 gcc 后报 `-clang`；两者都要由 NDK 提供。
3. **Impact**：G0 失败，源码包无法出包；不涉及用户运行时。
4. **Prerequisites**：`NDK_HOME`、`CARGO_HOME`、4 个 rustup target、`docs/version-pins.md`。
5. **Triage**：`bash scripts/check-android-target.sh` → 看 `DR03_PATH`、`NDK_AR` / `NDK_CLANG` 与 `ANDROID_CHECK_EXIT`；报错特征为 `cc-rs: failed to find tool "aarch64-linux-android-ar"` 或 `"...-clang"`；`cargo tree --target aarch64-linux-android -i openssl-sys` 应为空（若非空说明 TLS 口径被回退）。宿主若先报 `linker 'cc' not found`，那是缺宿主 gcc，装好后再看 NDK clang。
6. **Mitigation**：给 `NDK_HOME` 指到 NDK 根，脚本自动推 `PRE=$NDK_HOME/toolchains/llvm/prebuilt/*` 并同时导出 `AR_*` / `CC_*` / `*_LINKER`；或显式设
   `AR_aarch64_linux_android=<PRE>/bin/llvm-ar`、`CC_aarch64_linux_android=<PRE>/bin/aarch64-linux-android24-clang`、`CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=<同上>`。
   脚本 v2 已在 `music-dl-sidecar-rs/` 内运行（本仓无根 `Cargo.toml`），cargo-ndk 分支同理，**不要再用 `-p`**。
7. **Verification**：`bash scripts/gate.sh G0` 中 `deny_check` 与 4 target 全过；`check-android-target.sh` 退出 0。
8. **Rollback**：不改业务代码；若 NDK 实为 r27 及以下，按 DR-03 用**环境变量**设 RUSTFLAGS（勿写 `.cargo/config.toml`）。
9. **Escalation**：仍失败且报 `openssl-sys` → 说明 TLS 口径回退，升级到 `FEIYU_CORE_NETWORK_FAILED` 相关工单。
10. **Related**：`ADR-0006`、`docs/dependency-policy.md`、`编译环境_分工契约.md` 第 9 节。
11. **Changelog**：S0 G0 探针：原口径 `native-tls → openssl-sys` 失败；切 rustls 后收敛到本码。已排除"装 arm64 OpenSSL sysroot"（更重，不推荐）。状态 ✅（待你侧 NDK 路径回填后复验）。
