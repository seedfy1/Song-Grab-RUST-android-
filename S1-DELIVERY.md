# feiyu-android-S1-v4 交付说明（四件套 · 桌面专用代码 cfg 门控）

> 轮次：**S1 / v4**（仍是 S1，唯一变量 = 桌面专用 API 的 `cfg(desktop)` 门控 + mobile 编译面收敛）。
> 触发：工单 S1/v3（commit `a5418ab` / run `53071347352`）`log:default` 已消，APK 挂在 `cargo build --package songgrab` 的 17 个编译错。
> 解包：在已铺好的**断言清理后桌面基线 + v1~v5 + S1/v1~v3 累积树**上覆盖 `cp -a feiyu-android-S1-v4/. <源码根>/`。

## 一、变更文件清单

| 文件 | 类型 | 改动 |
|---|---|---|
| `src-tauri/src/lib.rs` | 改（首次入补丁包） | menu/tray 导入 `#[cfg(desktop)]`；Builder 拆链使 global-shortcut plugin 仅在 desktop 注册；setup 里 `register_all` 与整段托盘 `#[cfg(desktop)] {}` 包裹 |
| `src-tauri/src/l5/mod.rs` | 改（新入包） | `pub mod desktop_commands;` 拆 `#[cfg(desktop)]` 与 `#[cfg(mobile)] #[path="desktop_commands_mobile.rs"]` 两支 |
| `src-tauri/src/l5/desktop_commands_mobile.rs` | 新 | 13 个同名同参数命令桩 + `MiniWindowState`，返回明确不可用；`global_shortcut_state` 仍返回 L6 声明清单 |
| `src-tauri/src/l6_shortcuts.rs` | 改（新入包） | `use` / `register_all` / `registered_count` 加 `#[cfg(desktop)]`；`SHORTCUT_BINDINGS` / `SHORTCUT_ACTIONS` 与 tests 双平台保留 |
| `src-tauri/src/l5/commands.rs` | 改（新入包） | 第 24 行未用 `StdCommandRunner` 换成 `InProcessRunner`（修既存缺陷、消 warning）；`choose_out_dir` 拆 mobile 明确不可用 / desktop 原阻塞选目录两支 |
| `S1-DELIVERY.md` | 改 | 本文件 |

**未动**：`.github/workflows/android.yml`（与 v3 **逐字节一致**）、`capabilities/android.json`、`features.toml`、`scripts/`、`contracts/` 与 6 份生成物、`Cargo.toml`/`Cargo.lock`、`src-tauri/src/l5/desktop_commands.rs`（桌面版原文件一行未改）、`tests/`、`version-pins.md`、其余 docs/ADR、`src/` 前端。权限位沿用 v3（0644 / `scripts/*.sh` 0755），新源码文件 0644。

## 二、改动说明 + 归因假设

**唯一变量：把桌面专用 API 收敛到 `cfg(desktop)` 之内，让 Android 目标的编译面闭合。** 不写新业务逻辑、不改契约真相、不补 `INTERNET`（S2）、不提交 `gen/android`。

- **采纳执行端归因（确定，无需埋点）**：全仓 `cfg(desktop)`/`cfg(mobile)` 计数 0；Tauri 2 在 Android 下不提供 `tauri::menu`/`tauri::tray`、`tauri_plugin_global_shortcut::{Builder,GlobalShortcutExt,ShortcutState}`、`WebviewWindow` 的 `set_always_on_top`/`set_decorations`/`start_dragging`、`WebviewWindowBuilder::decorations`、`FileDialogBuilder::blocking_pick_folder`。17 个错全落在这些 API 上。
- **选桩模块而非"两个 generate_handler!"**：工单给了两种建议。选桩模块的理由是**命令列表保持一份**（INV-04 / Δ-06 单一事实源精神），`lib.rs` 的 `use l5::desktop_commands::*;` 与 `generate_handler![...]` 一个字不用改；前端 `invoke` 也不会因命令不存在而白屏，只是拿到明确 `info-insufficient`。`#[cfg(mobile)] #[path=...]` 是 Rust 标准的同名模块双实现写法。
- **INV-06 落地**：`desktop_commands.rs` 原文件**不删不改**，只在 `l5/mod.rs` 按目标切换实现；`l6_shortcuts.rs` 保留常量与测试，只门控依赖桌面 API 的部分。S8 的 `desktop_capability_cut` 内容被 S1 提前要求，此处一并兑现，`features.toml` 不翻开关（避免多文件变量）。
- **既存缺陷顺手修（工单 §6-6）**：`l5/commands.rs:674/676` 用 `InProcessRunner` 却无导入、24 行留着未用 `StdCommandRunner` —— 这条在桌面目标同样编不过，说明 39/14/19 全是静态 Python 断言、未跑过真实 `cargo build`。一行替换同时修两处，属编译面收敛的必要部分，不算额外业务变量。
- **工单 §6-7 建议本轮不做**：CI `gate` 加宿主 `cargo check -p songgrab` 需要 `libwebkit2gtk-4.1-dev` 等系统包，会引入新的失败面。按 INV-08 留 **S2 单列一轮**（装系统依赖 + 宿主 check），本轮 `android-shell` 的 `cargo build` 已能覆盖 Android 编译面。
- **归因假设**：17 个错的 API 全部被门控或换成桩后，`cargo build --package songgrab` 应过；下一站是 Gradle / Kotlin 阶段，若失败以 `android-shell.log` 为准。

## 三、你要执行的命令

```bash
cp -a feiyu-android-S1-v4/. <源码根>/
bash scripts/gen-contracts.sh --check          # CONTRACTS_OK: 6
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py
git add -A && git commit -m 'S1/v4: cfg(desktop)-gate desktop-only APIs, mobile command stubs, fix InProcessRunner import' && git push
```

CI 三 job：`gate`、`android-check`（保持全绿）、`android-shell`（本轮补齐）。
回交贴：`android-shell.log` + `android-template-pins.log` + `gen-layout-hint.log` + `gate.json` + `android-check.log` + commit hash + run id。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | `cargo build --package songgrab` 过 | `android-shell.log` 里 17 个 error 与 `could not compile songgrab (lib)` 均 0 次 |
| 2 | `android-shell` ✅ | 三 job 全绿 |
| 3 | 出包 | `APK_PATH` 非空、`APK_SIZE>0`，artifact 含 `.apk` |
| 4 | 四证 INV-09 | step 11 不再 skipped；`apksigner verify` 无 error、`aapt2 dump permissions`、`zipalign -c -P 16` 通过 |
| 5 | 门禁常驻 | 39/0 + 14/14 + 19/19 + 34/0、`CONTRACTS_OK: 6`、0 fail；`android-check.log` 保持 `NDK>=r28` |
| 6 | 桌面不回归 | `desktop_commands.rs` 未改；`lib.rs` 桌面分支装配链与原版等价；`Cargo.toml` 未动 |

**开窗验收（工单-S1-v1 §8，待 APK）**：`adb install -r` 能装；冷启动不白屏；旋转/字体缩放/深色模式重建不崩；16KB 页设备不 SIGSEGV；返回键层级正常、无闪退。另请**顺带点一次设置里的"选择保存目录"**：应返回明确不可用提示、不闪退（验证桩模块生效）。证据贴 logcat + 界面状态文字。

### 如实保留
- debug APK；release 签名 / AAB / SBOM / Release 在 S4。
- `aapt2 dump permissions` 若无 `android.permission.INTERNET`，属 **S2 端点轮次变量**，本轮不顺手补。
- 模板 `compileSdk = 37` 保持，`patch` 只钉 `targetSdk=36`（DR-02）。
- 官方 SDK/NDK 无稳定 linux-aarch64 构建；构建宿主 x86_64 runner。
- `cargo fmt --check` 既有差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`）与本包无关。
- G0 `deny_check` 仍 skipped，装 `cargo-deny` 后补跑，不阻塞。

## 五、下一轮唯一变量
**S2：端点配置/连通**（HTTPS 优先 + 域名白名单 + `INTERNET` 权限 + 失败如实 `generic/3`；L2/l4 落点、G2）+ 宿主 `cargo check` 系统依赖单列。S1/v4 出包并开窗验收通过后启动。

## 六、坐标
`S1/v4 / Δ-06,Δ-10,Δ-14 / G0,G1,G4,G5 / DR-01,DR-02,DR-03 / INV-04,INV-06,INV-07,INV-08,INV-09,INV-10 / C-01,C-06,C-07 / run 53071347352`
