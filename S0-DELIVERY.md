# feiyu-android-S0-v3 交付说明（四件套 · S0 收尾修订）

> 文件名用 ASCII，避免 zip 跨工具解包出现中文名乱码；正文为中文。
> 轮次：**S0 / v3**（仍是 S0 收尾，不是 S1）。执行端分支上的 v3 过渡补丁已吸收进本包，
> 以本包为唯一基线；不要两处各改一半。
> 解包：在已铺好的**断言清理后桌面基线**上覆盖 `cp -a feiyu-android-S0-v3/. <源码根>/`。
> 前提：214 文件基线（sha256 `6e4b51fd…`、目录计数 57/12/14、覆盖前 39 PASS / 0 FAIL、Q39 存在）。

---

## 一、变更文件清单（相对 v2，共 2 个文件）

| 文件 | 改动 | 来源 |
|---|---|---|
| `.github/workflows/android.yml` | 去掉 `android-actions/setup-android@v3`；直接用 runner 预装 sdkmanager；修安装步骤 SIGPIPE 141；`rust-cache` 两个 job 都加 `workspaces: music-dl-sidecar-rs` | 执行端 run 53004824241 只读回执 |
| `S0-DELIVERY.md` | 本文件，更新为 v3 四件套 | — |

**未动**：`contracts/feiyu.toml`、6 份生成物、两处 `Cargo.toml`、两份 `Cargo.lock`、`tests/`、
全部 `scripts/`、`docs/`、7 篇 ADR、`deny.toml`、`gate.sh`、`diag-bundle.sh`、桌面业务源码。
即：**本轮没有新增任何业务变量**。

---

## 二、改动说明 + 归因假设

**本轮唯一变量：android-check job 的接线收尾（仍是 S0 出口第 3 项的达成手段）。**
不碰业务代码、不改契约真相、不 `tauri android init`、不出 APK。

- **裁决：不让执行端动手改 CI。** 按工作分工，workflow 属产出端源码包内容；执行端只跑和验、
  回工单。你给的诊断（SIGPIPE 141 / pipefail / rust-cache 根目录）证据齐、归因准，采纳；
  但改由本包统一收口，不标"执行端补丁"，避免再出现双基线。
- **不采纳你给的两个一行级修法**，理由：去掉 `pipefail` 会丢掉管道错误检测；给安装命令补
  `|| true` 会掩盖 sdkmanager 真失败。改用 **`< <(yes)` 进程替换**——不是管道，`yes` 的
  SIGPIPE 不影响主命令退出码，`set -uo pipefail` 原样保留；再加**独立后置校验**
  `test -f $NDK_ROOT/source.properties` + `grep Pkg.Revision`，真失败照样被抓到且留证据。
- **setup-android@v3 下线**：它硬编码安装已下线的 `sdkmanager tools` 包；runner 预装的
  `/usr/local/lib/android/sdk/cmdline-tools/latest/bin/sdkmanager` 已由你的日志证实可用，
  脚本用 `command -v` 优先、绝对路径兜底，并打印 `SDKMANAGER` / `ANDROID_ROOT` 便于工单归因。
- **rust-cache**：本仓 `Cargo.toml` 在 `music-dl-sidecar-rs/` 子目录，根目录 `cargo metadata`
  报 Error（不失败但缓存没生效）。两个 job 都补 `with: workspaces: music-dl-sidecar-rs`，
  不换 action、不改缓存策略。
- **归因假设**：NDK r28c 已 100% 下载解压，TLS 方向无问题；剩余阻塞纯属 shell 退出码，
  修完即可执行到真正的 `cargo check --target aarch64-linux-android`。

---

## 三、你要执行的命令

```bash
cp -a feiyu-android-S0-v3/. <源码根>/

# 本地静态自检（无需 NDK）
bash scripts/gen-contracts.sh --check               # CONTRACTS_OK: 6 generated artifacts in sync
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py

# 提交并 push（token 你持有，不写进仓库/workflow）
git add -A && git commit -m 'S0/v3: CI sdkmanager wiring + SIGPIPE fix + rust-cache workspaces' && git push
```

CI 两个 job：`gate`（产物 `gate-summary/gate.json`）、`android-check`（产物
`android-check/android-check.log`）。回交工单贴：`android-check.log` + `gate.json` +
新 commit hash + CI run id。判据是日志里 `ANDROID_CHECK_EXIT=0` 且出现
`NDK_TOOLCHAIN` / `NDK_CLANG` / `PINNED_NDK`。

---

## 四、本轮验收清单（S0 出口 4/4）

| # | 出口条件 | 归属 | v3 期望 |
|---|---|---|---|
| 1 | G0 全过（4 target + deny check） | 双方 | 保持 16 pass / 0 fail |
| 2 | G1 基线 39/0 + 14/14 + 19/19 + 生成物无漂移 | 双方 | 保持 `CONTRACTS_OK: 6` |
| 3 | `cargo check --target aarch64-linux-android` 在 NDK clang 下过 | **CI runner** | **本轮补齐** |
| 4 | `docs/version-pins.md` S0 相关项无 `[U]` | 双方 | 已重界定成立 |

**附带验收**：`Pin SDK/NDK` step 以 0 退出（不再出现 `yes: standard output: Broken pipe`）；
`android-check` artifact 存在；rust-cache 日志不再报 `could not find 'Cargo.toml'`。

### 如实保留的限制
- 构建宿主是 x86_64 runner；官方 Android SDK/NDK 无稳定 linux-aarch64 构建（r31-beta1 才有 alpha）。
- 真机 adb / Shizuku 授权 S1 装机前再给，不阻塞 S0。
- `cargo fmt --check` 有一批**原有**差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`），
  与源码包无关；按纪律不改业务代码掩盖。
- `gate.sh` 里 `skipped` / `info` 不算 `pass`；G5-3 留 S3，四证工具在出包轮次。

### 下一轮唯一变量（S0 4/4 全过后才启动）
**S1：最小 Android 壳能装**（`tauri android init` 仅一次、`capabilities/android.json`、
`bundle.android` minSdk 24 / targetSdk 36、log 插件 7 tag、`features.toml` 骨架、同一 workflow 加出包 job）。

---

## 五、挂接坐标
`S0/v3 / Δ-10,Δ-06 / G0,G1,G4,G5 / DR-01,DR-03 / INV-08 / R-01`
