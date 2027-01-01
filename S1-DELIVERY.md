# feiyu-android-S1-v1 交付说明（四件套 · 第二段代码）

> **S0 出口 4/4 已达成**（工单 S0/v5，commit `ea562b0` / run `53067931273`，`ANDROID_CHECK_EXIT=0`、首次出现 `Compiling`/`Finished`）。本包是按约定触发的**第二段代码**：S1 最小 Android 壳能装。
> 解包：在已铺好的**断言清理后桌面基线 + v1~v5 补丁累积树**上覆盖 `cp -a feiyu-android-S1-v1/. <源码根>/`。

## 一、变更文件清单

| 文件 | 类型 | 改动 |
|---|---|---|
| `.github/workflows/android.yml` | 改 | **新增 `android-shell` job**；`gate` / `android-check` 两 job 原样保留 |
| `scripts/patch-android-gradle.sh` | 新 | init 后幂等钉 `minSdk 24` / `targetSdk 36` / `ndkVersion`（DR-02） |
| `scripts/check-android-target.sh` | 改 | 修 S0/v5 工单 §6 的 DR-03 判定 bug（`tr -dc '0-9.'` → `sed 's/.*= *//'`），**非业务变量**，随本包一次收口省一轮 CI 往返 |
| `src-tauri/capabilities/android.json` | 新 | Tauri 2 移动端 capability：`core:default` + `log:default`，windows=`main`，platforms=`android` |
| `src-tauri/features.toml` | 新 | 特性开关骨架，7 项默认仅 `android_shell=true` |
| `docs/version-pins.md` | 改 | §5.2 两项消解方式改为指向 S1 的落盘证据 |
| `S1-DELIVERY.md` | 新 | 本文件 |

**未动**：`contracts/` 与 6 份生成物、`Cargo.toml`/`Cargo.lock`、`tests/`、桌面业务源码、其余 scripts/docs/ADR。权限位沿用 v5（0644 / `scripts/*.sh` 0755）。

## 二、改动说明 + 归因假设

**唯一变量：最小 Android 壳能装（debug APK + 四证）。** 不写业务代码、不改契约真相、不提交 `gen/android`。

- `needs: [gate, android-check]` 保证 S0 4/4 才出包；`android-shell` 复用 v5 已验证的 SDK/NDK 接线（无 sccache），加 `setup-node 24` 供前端与 `npx tauri`。
- **INV-07 口径**：CI 干净 checkout 时 `if [ ! -d gen/android ]` 守卫下 init 一次，仅用于构建；**`gen/android` 入库由执行端在 S1 工单确认后单独 commit**，本包不预生成、不提交。
- **DR-01 落地**：init 后把 `gradle-wrapper.properties` 与 AGP/Kotlin/compileSdk/minSdk/targetSdk/ndkVersion 行写进 `android-template-pins.log`，作为 `docs/version-pins.md` §5.2 回填 `[F]` 的证据，不手写臆测。
- **DR-02**：`patch-android-gradle.sh` 把模板的 minSdk/targetSdk 钉到 24/36，`ndkVersion` 取 `PINNED_NDK`；幂等，只碰 gradle 文件。
- **S0/v5 §6 顺手修**：`DR03_PATH` 现在应打印 `NDK>=r28 (不需 RUSTFLAGS)`。该修复对 S0 的 check 结果无影响（不链接），但避免 S1 真链接时日志口径误导。
- **四证 INV-09**：`apksigner verify --print-certs` / `aapt2 dump permissions` / `zipalign -c -P 16 -v 4` / ELF LOAD 对齐观察，全部写进 `android-shell.log`。

## 三、你要执行的命令

```bash
cp -a feiyu-android-S1-v1/. <源码根>/
bash scripts/gen-contracts.sh --check          # CONTRACTS_OK: 6
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py
git add -A && git commit -m 'S1/v1: minimal Android shell APK job + DR03 fix + capabilities/features skeleton' && git push
```

CI 三 job：`gate`、`android-check`（应保持 v5 全绿）、`android-shell`（新）。
回交贴：`android-shell.log` + `android-template-pins.log` + `gate.json` + `android-check.log` + commit hash + run id。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | `android-shell` ✅ | 三 job 全绿 |
| 2 | 出包 | `APK_PATH` 非空、`APK_SIZE>0`，artifact `android-shell` 含 `.apk` |
| 3 | 钉值 | patch 输出 `minSdk=24 targetSdk=36`；`android-template-pins.log` 有 Gradle/AGP/Kotlin 实际值 |
| 4 | 四证 | log 里 `apksigner verify` 无 error、`aapt2 dump permissions` 含 `android.permission.INTERNET`（若无，S2 补）、`zipalign -c -P 16` 通过 |
| 5 | DR-03 | `android-check.log` 现在打印 `NDK>=r28 (不需 RUSTFLAGS)`，不再 `<=r27` |
| 6 | 门禁常驻 | 39/0 + 14/14 + 19/19 + 34/0、`CONTRACTS_OK: 6`、0 fail |

**开窗验收（你那端，静态断言挡不住）**：`adb install -r` 能装、冷启动不白屏、返回键层级、通知权限弹窗、旋转/字体缩放重建、16KB 页设备不 SIGSEGV；`diag-bundle.sh` 能产脱敏包，三个 logcat tag 有输出。证据贴 logcat + 通知/锁屏状态文字。

### 如实保留
- 这是 **debug APK**，release 签名 / AAB / SBOM / Release 在 S4；`INTERNET` 权限若模板未带，属 S2 端点轮次变量，**本轮不顺手补**。
- 官方 SDK/NDK 无稳定 linux-aarch64 构建；构建宿主为 x86_64 runner。
- `cargo fmt --check` 既有差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`）与本包无关，不改业务代码掩盖。
- G0 的 `deny_check` 仍 skipped，装 `cargo-deny` 后补跑，不阻塞。

## 五、下一轮唯一变量
**S2：端点配置/连通**（`endpoints.json` 为空 → HTTPS 优先 + 域名白名单 + `INTERNET` 权限 + 失败如实 `generic/3`；L2/l4 落点、G2）。

## 六、坐标
`S1/v1 / Δ-06,Δ-10 / G0,G1,G4,G5 / DR-01,DR-02,DR-03 / INV-07,INV-08,INV-09 / C-07`
