# feiyu-android-S1-v3 交付说明（四件套 · S1 capability 权限修订）

> 轮次：**S1 / v3**（仍是 S1，唯一变量 = android capability 权限收敛到真实存在的插件）。
> 解包：在已铺好的**断言清理后桌面基线 + v1~v5 + S1/v1 + S1/v2 累积树**上覆盖 `cp -a feiyu-android-S1-v3/. <源码根>/`。

## 一、变更文件清单（相对 v2，共 2 个文件）

| 文件 | 改动 |
|---|---|
| `src-tauri/capabilities/android.json` | `permissions` 删 `"log:default"`，只留 `["core:default"]`；description 同步去掉"日志插件所需权限"措辞，写明日志权限留到 S3/S7 连同依赖与初始化一起加 |
| `S1-DELIVERY.md` | 本文件，更新为 v3 四件套 |

**未动**：`.github/workflows/android.yml`（与 v2 **逐项一致**，三 job 不变）、`scripts/patch-android-gradle.sh`、`check-android-target.sh`、`contracts/` 与 6 份生成物、`features.toml`、`Cargo.toml`/`Cargo.lock`、`src-tauri/src/lib.rs`、`tests/`、`version-pins.md`、桌面业务源码、其余 scripts/docs/ADR。权限位沿用 v2（0644 / `scripts/*.sh` 0755）。

## 二、改动说明 + 归因假设

**唯一变量：把 android capability 的权限收敛到工程里真实存在的插件。** 不写业务代码、不加依赖、不改契约真相、不补 `INTERNET`（S2）、不提交 `gen/android`。

- **采纳执行端归因（确定，无需埋点）**：v1 新增的 `capabilities/android.json` 写了 `"log:default"`，但本仓 `src-tauri/Cargo.toml` 只有 `tauri-plugin-dialog` / `tauri-plugin-global-shortcut` / `tauri-plugin-opener`，`lib.rs` 仅三处 `.plugin(...)`（已核对基线 229~231 行），**无 `tauri-plugin-log`**。tauri-build 生成 ACL 时没有 `log:*` 权限集 → `Permission log:default not found, expected one of core:default, ... (全是 core:*)` → songgrab 的 build.rs 失败 → `cargo build` 失败 → APK 构建中断。与路径、工具链、NDK、源码逻辑无关。
- **选 A，否决 B**：S1 只验"壳能装"，权限面越小越好；B 要同时补 `tauri-plugin-log = "2"` 依赖 + `lib.rs` 的 `.plugin(...)` 初始化，多一个变量、动业务文件，违反 INV-08。日志权限留到 **S3/S7 需要时连同依赖与初始化一起加**，已写进 description 防止下轮又凭空引用。
- **不动 `$schema`**：执行端确认 `../gen/schemas/mobile-schema.json` 在 init 后存在（布局日志 maxdepth 3 未展开 schemas 目录，非缺失），本轮无报错。
- **v2 的路径修复全部生效**：step 8 init ✅、step 9 patch ✅（`PATCH_SUMMARY minSdk=24 targetSdk=36 ndkVersion=28.2.13676358 files=1/3`）、`android-check` ✅ `NDK>=r28`、`--- actual layout ---` 段已判明是标准 `app/ + buildSrc/`，`songgrab` 只是产物命名前缀（`TAURI_ANDROID_PACKAGE_NAME_PREFIX=com_songgrab`、`APP_NAME=app`），无 songgrab 模块目录。这些结论固化，不再重辩。
- **归因假设**：删掉 `log:default` 后 ACL 只剩 `core:default`（在 expected 列表内），cargo build 应能过；下一站是 Gradle 阶段，若失败以 `android-shell.log` 为准。

## 三、你要执行的命令

```bash
cp -a feiyu-android-S1-v3/. <源码根>/
bash scripts/gen-contracts.sh --check          # CONTRACTS_OK: 6
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py
git add -A && git commit -m 'S1/v3: drop log:default from android capability (plugin not present)' && git push
```

CI 三 job：`gate`、`android-check`（保持全绿）、`android-shell`（本轮补齐）。
回交贴：`android-shell.log` + `android-template-pins.log` + `gen-layout-hint.log` + `gate.json` + `android-check.log` + commit hash + run id。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | `android-shell` ✅ | 三 job 全绿，step 10 不再报 `Permission log:default not found` |
| 2 | 出包 | `APK_PATH` 非空、`APK_SIZE>0`，artifact `android-shell` 含 `.apk` |
| 3 | 四证 INV-09 | step 11 不再 skipped；`apksigner verify` 无 error、`aapt2 dump permissions`、`zipalign -c -P 16` 通过 |
| 4 | 钉值 | `PATCH_SUMMARY minSdk=24 targetSdk=36 ndkVersion=28.2.13676358`；`android-template-pins.log` 保留 Gradle 9.9.2 / AGP 9.5.2 / Kotlin 2.2.10 / compileSdk 37 |
| 5 | 门禁常驻 | 39/0 + 14/14 + 19/19 + 34/0、`CONTRACTS_OK: 6`、0 fail；`android-check.log` 保持 `NDK>=r28` |
| 6 | 桌面不回归 | `Cargo.toml` / `lib.rs` 未改，`capabilities/default.json` 未动 |

**开窗验收（工单-S1-v1 §8，待 APK）**：`adb install -r` 能装；冷启动不白屏；旋转/字体缩放/深色模式重建不崩；16KB 页设备不 SIGSEGV（`adb logcat -b crash -d`）；返回键层级正常、无闪退。证据贴 logcat + 界面状态文字。

### 如实保留
- 这是 **debug APK**；release 签名 / AAB / SBOM / Release 在 S4。
- 模板 `compileSdk = 37`，patch 只钉 `targetSdk=36`（DR-02），compileSdk 保持模板值，不臆改。
- `aapt2 dump permissions` 若无 `android.permission.INTERNET`，属 **S2 端点轮次变量**，本轮不顺手补。
- 官方 SDK/NDK 无稳定 linux-aarch64 构建；构建宿主为 x86_64 runner。
- `cargo fmt --check` 既有差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`）与本包无关。
- G0 `deny_check` 仍 skipped，装 `cargo-deny` 后补跑，不阻塞。
- 覆盖时若出现仅 mode 位变化，按工单做法 `git checkout` 恢复，不入提交。

## 五、下一轮唯一变量
**S2：端点配置/连通**（`endpoints.json` 为空 → HTTPS 优先 + 域名白名单 + `INTERNET` 权限 + 失败如实 `generic/3`；L2/l4 落点、G2）。S1/v3 出包并开窗验收通过后启动。

## 六、坐标
`S1/v3 / Δ-06,Δ-10 / G0,G1,G4,G5 / DR-01,DR-02,DR-03 / INV-07,INV-08,INV-09 / C-01,C-06,C-07 / run 53070218072`
