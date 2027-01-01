# feiyu-android-S1-v5 交付说明（四件套 · 生命周期标注修订）

> 轮次：**S1 / v5**（仍是 S1，唯一变量 = 修一处 `E0521` 生命周期标注）。
> 触发：工单 S1/v4（commit `66aab2a` / run `53073253567`）——17 个错全消，`cargo build --package songgrab` 只剩 **1** 个错。
> 解包：在已铺好的**断言清理后桌面基线 + v1~v5 + S1/v1~v4 累积树**上覆盖 `cp -a feiyu-android-S1-v5/. <源码根>/`。

## 一、变更文件清单（相对 v4，共 2 个文件）

| 文件 | 改动 |
|---|---|
| `src-tauri/src/l5/desktop_commands_mobile.rs` | 第 16 行 `fn denied(cmd: &str)` → `fn denied(cmd: &'static str)`（**仅此一行**） |
| `S1-DELIVERY.md` | 本文件，更新为 v5 四件套 |

**未动**：`.github/workflows/android.yml`（与 v4 **逐字节一致**）、`lib.rs`、`l5/mod.rs`、`l5/commands.rs`、`l5/desktop_commands.rs`、`l6_shortcuts.rs`、`l5/outcome.rs`、`capabilities/android.json`、`features.toml`、`scripts/`、`contracts/` 与 6 份生成物、`Cargo.toml`/`Cargo.lock`、`tests/`、桌面业务源码、`src/` 前端、其余 docs/ADR。权限位沿用 v4。

## 二、改动说明 + 归因假设

**唯一变量：把 helper 的引用生命周期对齐 `CommandOutcome` 的契约。** 不写业务逻辑、不改契约真相、不补 `INTERNET`（S2）、不提交 `gen/android`。

- **采纳工单方案 A（一行）**：`src-tauri/src/l5/outcome.rs:23` 的 `CommandOutcome.command: &'static str`、`:46` 的 `pub fn failed(command: &'static str, ...)` 要求传入 `'static`；v4 新增的桩 helper 写成 `fn denied(cmd: &str)`，借用只活在函数体内，传给 `failed` 时要求 `'1: 'static` → `E0521 borrowed data escapes outside of function`。13 个调用点传的都是字符串字面量（本身 `'static`），**只差 helper 签名这一个标注**，把签名改成 `&'static str` 即可，不动 `outcome.rs`。
- **否决方案 B**：`Box::leak` 会泄漏且丑，且无必要；`outcome.rs` 的 `'static` 契约是既定设计（`ok`/`insufficient`/`failed` 三处一致），改它属于扩散变量，违反 INV-08。
- **工单已确认的战果固化**：`E0432` / `E0599` / `E0425` / `E0433` / `Permission log:default` 全部 0 次；13 个移动桩命令与 `desktop_commands.rs` 同名同参数名；`android-check` 保持 `DR03_PATH=NDK>=r28` + `ANDROID_CHECK_EXIT=0`；四套静态门禁全绿、`CONTRACTS_OK: 6`、gate.json 与 CI 逐字节一致。v4 的 cfg 门控与桩模块路线有效，不再重辩。
- **归因假设**：这一行改完 `songgrab` lib 应编过，进入 **Gradle / Kotlin 打包阶段**。工单已提示 `songgrab` 与 `music-dl-sidecar-rs` 并行编译属正常现象；若下一站失败，一切以新的 `android-shell.log` 为准，不提前猜。

## 三、你要执行的命令

```bash
cp -a feiyu-android-S1-v5/. <源码根>/
bash scripts/gen-contracts.sh --check          # CONTRACTS_OK: 6
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py
git add -A && git commit -m 'S1/v5: fix E0521 in mobile command stub (denied takes &static str)' && git push
```

CI 三 job：`gate`、`android-check`（保持全绿）、`android-shell`（本轮补齐）。
回交贴：`android-shell.log` + `android-template-pins.log` + `gen-layout-hint.log` + `gate.json` + `android-check.log` + commit hash + run id。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | `E0521` 消 | `android-shell.log` 里 `E0521` / `borrowed data escapes` 均 0 次，`could not compile songgrab (lib)` 0 次 |
| 2 | `android-shell` ✅ | 三 job 全绿 |
| 3 | 出包 | `APK_PATH` 非空、`APK_SIZE>0`，artifact 含 `.apk` |
| 4 | 四证 INV-09 | step 11 不再 skipped；`apksigner verify` 无 error、`aapt2 dump permissions`、`zipalign -c -P 16` 通过 |
| 5 | 门禁常驻 | 39/0 + 14/14 + 19/19 + 34/0、`CONTRACTS_OK: 6`、0 fail；`android-check.log` 保持 `NDK>=r28` |
| 6 | 单变量 | 除上述 2 文件外无内容变更；`android.yml` 与 v4 逐字节一致 |

**开窗验收（工单-S1-v1 §8 + v4 §7 新增项，待 APK）**：`adb install -r` 能装；冷启动不白屏；旋转/字体缩放/深色模式重建不崩；16KB 页设备不 SIGSEGV；返回键层级正常、无闪退；**「选择保存目录」入口点一次 → 应返回明确不可用提示（`Android 端暂不支持目录选择（info-insufficient）`）、不闪退**。证据贴 logcat + 界面状态文字。

### 如实保留
- debug APK；release 签名 / AAB / SBOM / Release 在 S4。
- `aapt2 dump permissions` 若无 `android.permission.INTERNET`，属 **S2 端点轮次变量**，本轮不顺手补。
- 模板 `compileSdk = 37` 保持，`patch` 只钉 `targetSdk=36`（DR-02）。
- 官方 SDK/NDK 无稳定 linux-aarch64 构建；构建宿主 x86_64 runner。
- `cargo fmt --check` 既有差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`）与本包无关。
- G0 `deny_check` 仍 skipped，装 `cargo-deny` 后补跑，不阻塞。
- CI gate 加宿主 `cargo check`（工单 S1/v3 §6-7）留 S2 单列，本轮不引入系统依赖。

## 五、下一轮唯一变量
**S2：端点配置/连通**（HTTPS 优先 + 域名白名单 + `INTERNET` 权限 + 失败如实 `generic/3`；L2/l4 落点、G2）+ 宿主 `cargo check` 系统依赖单列。S1/v5 出包并开窗验收通过后启动。

## 六、坐标
`S1/v5 / Δ-06,Δ-10,Δ-14 / G0,G1,G4,G5 / DR-01,DR-02,DR-03 / INV-04,INV-06,INV-07,INV-08,INV-09,INV-10 / C-01,C-06,C-07 / run 53073253567`
