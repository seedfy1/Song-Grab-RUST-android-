# feiyu-android-S1-v2 交付说明（四件套 · S1 路径口径修订）

> 轮次：**S1 / v2**（仍是 S1，唯一变量 = 路径口径改 `src-tauri/gen/android`）。
> 解包：在已铺好的**断言清理后桌面基线 + v1~v5 + S1/v1 累积树**上覆盖 `cp -a feiyu-android-S1-v2/. <源码根>/`。

## 一、变更文件清单（相对 v1，共 3 个文件）

| 文件 | 改动 |
|---|---|
| `.github/workflows/android.yml` | `android-shell` job 内 8 处 `gen/android` → `src-tauri/gen/android`；init 校验改 `find` 兜底；`android-template-pins.log` 追加 `find ... -maxdepth 3 -print`；APK 查找改根；上传 path 改 `**/*.apk` glob 并补 `gen-layout-hint.log` / `if-no-files-found: warn` |
| `scripts/patch-android-gradle.sh` | 不再写死 `gen/android/app/build.gradle.kts`，改 `find "$GEN" -maxdepth 2 -name build.gradle.kts` 收集全部候选，只对含 `android{}`/`defaultConfig` 的文件幂等替换，并打印候选与实际命中 |
| `S1-DELIVERY.md` | 本文件，更新为 v2 四件套 |

**未动**：`gate` / `android-check` 两 job（与 v1、v5 **逐项一致**）、`check-android-target.sh`（DR-03 修复保持）、`contracts/` 与 6 份生成物、`capabilities/android.json`、`features.toml`、`Cargo.toml`/`Cargo.lock`、`tests/`、`version-pins.md`、桌面业务源码、其余 scripts/docs/ADR。权限位沿用 v1（0644 / `scripts/*.sh` 0755）。

## 二、改动说明 + 归因假设

**唯一变量：init 产物的路径口径。** 不写业务代码、不改契约真相、不补 `INTERNET`（属 S2）、不提交 `gen/android`。

- **照单采纳执行端归因**：`npx tauri android init` 本身 **成功**（日志 `Project generated successfully!`），但 Tauri 2 把工程生成在 **`src-tauri/gen/android/`**，而 v1 的「init 校验 / DR-01 落盘 / 打补丁 / 找 APK」四条路径全写死仓库根 `gen/android` → `test -f ...` 判 FATAL。与工具链、源码、NDK 配置无关。
- **不写死模块名**：init 日志 Info 行出现 `.../src-tauri/gen/android/songgrab`，`songgrab` 这一层是模块目录还是 `rootProject.name` 尚未确认。故 init 校验、patch 目标、gradle 值抓取**全部改 `find` 兜底**，并按工单诉求把 `find src-tauri/gen/android -maxdepth 3 -print` 写进 `android-template-pins.log`，下一轮一眼可确认实际布局。
- **上传步骤**：v1 的 `${{ env.APK_PATH }}` 在失败时为空串、只给 warning；改 `**/*.apk` glob（build step 里 `test -n "$APK"` 仍显式失败，不放过真失败），并补 `gen-layout-hint.log`、`if-no-files-found: warn`。
- **`gate`/`android-check` 一行不动**：它们已全绿，且 DR-03 修复生效（工单确认打印 `NDK>=r28 (不需 RUSTFLAGS)`）。

### 对你「顺带确认」的答复（已读基线实测，非推测）
- `package.json`：`name: songgrab-tauri`、`type: module`、scripts **只有** `"tauri": "tauri"`，devDependencies **只有** `@tauri-apps/cli ^2.13.1`，**无 build 脚本**。与 CI 里 `added 3 packages in 3s` 一致。
- `src-tauri/tauri.conf.json`：`frontendDist: "../src"`（相对 `src-tauri/` → 仓库根 `src/`）、`beforeDevCommand: ""`、`devUrl: null`，**`beforeBuildCommand` 未定义**。
- 仓库根 `src/` 实际 **14 个文件**（工单写 8 个，小修正）：`index.html`、`main.js`、`player.js`、`icon-buttons.css`、`player.css`、`style.css` + `assets/` 下 8 个图标/吉祥物。
- **结论**：`tauri android build` **不会再跑前端构建**，直接把 `src/` 当 dist 打进 WebView assets。`npm install` 只为拿到 `npx tauri` CLI，不产出新前端产物。S1 这一层无需引入 Vite/npm build。

## 三、你要执行的命令

```bash
cp -a feiyu-android-S1-v2/. <源码根>/
bash scripts/gen-contracts.sh --check          # CONTRACTS_OK: 6
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py
git add -A && git commit -m 'S1/v2: fix init output path to src-tauri/gen/android, find-based gradle discovery' && git push
```

CI 三 job：`gate`、`android-check`（保持全绿）、`android-shell`（本轮补齐）。
回交贴：`android-shell.log` + `android-template-pins.log` + `gen-layout-hint.log` + `gate.json` + `android-check.log` + commit hash + run id。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | `android-shell` ✅ | 三 job 全绿，step 8 不再 FATAL |
| 2 | 出包 | `APK_PATH` 非空、`APK_SIZE>0`，artifact `android-shell` 含 `.apk` |
| 3 | 布局证据 | `android-template-pins.log` 内 `--- actual layout ---` 段可见 `src-tauri/gen/android` 真实树；`songgrab` 层归属可判 |
| 4 | 钉值 | patch 输出 `PATCH_SUMMARY minSdk=24 targetSdk=36`、至少 1 个 `PATCHED -> ...`；`android-template-pins.log` 有 Gradle/AGP/Kotlin 实际值 |
| 5 | 四证 | `apksigner verify` 无 error、`aapt2 dump permissions`、`zipalign -c -P 16` 通过；`aapt2 dump permissions` 若无 `INTERNET` 属 S2 变量，本轮不顺手补 |
| 6 | 门禁常驻 | 39/0 + 14/14 + 19/19 + 34/0、`CONTRACTS_OK: 6`、0 fail；`android-check.log` 保持 `NDK>=r28` |

**开窗验收（你那端，工单 §8 逐条）**：`adb install -r` 能装；冷启动不白屏；旋转/字体缩放/深色模式重建不崩；16KB 页设备不 SIGSEGV（`adb logcat -b crash -d`）；返回键层级正常、无闪退。证据贴 logcat + 界面状态文字。

### 如实保留
- debug APK；release 签名 / AAB / SBOM / Release 在 S4。
- 官方 SDK/NDK 无稳定 linux-aarch64 构建；构建宿主为 x86_64 runner。
- `cargo fmt --check` 既有差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`）与本包无关。
- G0 `deny_check` 仍 skipped，装 `cargo-deny` 后补跑，不阻塞。
- 覆盖时若出现仅 mode 位变化（Cargo.lock×2 / Cargo.toml×2 / test_m3_prefetch_static.py），按工单做法 `git checkout` 恢复，不入提交。

## 五、下一轮唯一变量
**S2：端点配置/连通**（`endpoints.json` 为空 → HTTPS 优先 + 域名白名单 + `INTERNET` 权限 + 失败如实 `generic/3`；L2/l4 落点、G2）。

## 六、坐标
`S1/v2 / Δ-06,Δ-10 / G0,G1,G4,G5 / DR-01,DR-02,DR-03 / INV-07,INV-08,INV-09 / C-07 / run 53069304487`
