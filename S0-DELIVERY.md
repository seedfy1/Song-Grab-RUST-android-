# feiyu-android-S0-v4 交付说明（四件套 · S0 收尾修订）

> 文件名用 ASCII，避免 zip 跨工具解包出现中文名乱码；正文为中文。
> 轮次：**S0 / v4**（仍是 S0 收尾，不是 S1）。以本包为唯一基线。
> 解包：在已铺好的**断言清理后桌面基线**上覆盖 `cp -a feiyu-android-S0-v4/. <源码根>/`。
> 前提：214 文件基线（sha256 `6e4b51fd…`、目录计数 57/12/14、覆盖前 39 PASS / 0 FAIL、Q39 存在）。

---

## 一、变更文件清单（相对 v3，共 2 个文件）

| 文件 | 改动 | 来源 |
|---|---|---|
| `.github/workflows/android.yml` | 修 `ANDROID_ROOT` 路径推导（v3 三层 dirname 少剥一层）；调 sdkmanager 前 `export ANDROID_HOME/ANDROID_SDK_ROOT`；两处 `yes` 的 stderr 重定向 | 工单 S0/v3 run 53065901165 |
| `S0-DELIVERY.md` | 本文件，更新为 v4 四件套 | — |

**未动**：`contracts/`、6 份生成物、两处 `Cargo.toml`、两份 `Cargo.lock`、`tests/`、
全部 `scripts/`、`docs/`、7 篇 ADR、`deny.toml`、`gate.sh`、`diag-bundle.sh`、桌面业务源码。
**打包卫生（不改内容）**：v3 的 zip 权限位混杂（600/644），解包后 git 报 12 个 mode change；
v4 统一为普通文件 0644 / `scripts/*.sh` 0755，覆盖后不应再出现无关 mode 变更。

---

## 二、改动说明 + 归因假设

**本轮唯一变量：SDK 根目录推导接线（仍是 S0 出口第 3 项的达成手段）。**
不碰业务代码、不改契约真相、不 `tauri android init`、不出 APK。

- **执行端归因照单全收**：v3 的 `ANDROID_ROOT="$(dirname "$(dirname "$(dirname "$SDKMANAGER")")")"`
  从 `/usr/local/lib/android/sdk/cmdline-tools/latest/bin/sdkmanager` 只剥 3 层，得到
  `/usr/local/lib/android/sdk/cmdline-tools`，于是 `NDK_ROOT` 错位报
  `FATAL: NDK source.properties missing`。NDK r28c 本身已 100% 下载解压，安装没失败。
- **修法**：优先 `sed 's|/cmdline-tools/.*||'` 精确削到 SDK 根；路径不含 `/cmdline-tools/`
  时回退 4 层 dirname；加 `test -d "$ANDROID_ROOT/cmdline-tools"` 前置断言；
  **在调 sdkmanager 之前** `export ANDROID_HOME` + `ANDROID_SDK_ROOT`，消除按自身位置推根的歧义。
- **`< <(yes)` 已验证有效**：v3 里它解决了 SIGPIPE 141 的退出码传染，step 不再在安装后中断，
  能走到后置校验。残留的 2 次 `yes: standard output: Broken pipe` 只是 yes 写 stderr 的字面量
  （607 行 `--licenses`、701 行安装），不影响结果；v4 用 `yes 2>/dev/null` 两处消掉，日志更干净。
- **rust-cache**：v3 的 `workspaces: music-dl-sidecar-rs` 已生效（两 job 日志 0 次
  `could not find 'Cargo.toml'`），v4 不动。
- **归因假设**：剩余阻塞纯属脚本内路径算术，与工具链、源码、TLS 口径无关。修完即可执行到
  真正的 `cargo check --target aarch64-linux-android`。

---

## 三、你要执行的命令

```bash
cp -a feiyu-android-S0-v4/. <源码根>/

bash scripts/gen-contracts.sh --check               # CONTRACTS_OK: 6 generated artifacts in sync
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py

git add -A && git commit -m 'S0/v4: fix ANDROID_ROOT derivation, export ANDROID_HOME before sdkmanager' && git push
```

CI 两个 job：`gate`（`gate-summary/gate.json`）、`android-check`（`android-check/android-check.log`）。
回交工单贴：`android-check.log` + `gate.json` + 新 commit hash + CI run id。
判据：日志里 `ANDROID_CHECK_EXIT=0` 且出现 `NDK_TOOLCHAIN` / `NDK_CLANG` / `PINNED_NDK`。

---

## 四、本轮验收清单（S0 出口 4/4）

| # | 出口条件 | 归属 | v4 期望 |
|---|---|---|---|
| 1 | G0 全过（4 target + deny check） | 双方 | 保持 16 pass / 0 fail |
| 2 | G1 基线 39/0 + 14/14 + 19/19 + 生成物无漂移 | 双方 | 保持 `CONTRACTS_OK: 6` |
| 3 | `cargo check --target aarch64-linux-android` 在 NDK clang 下过 | **CI runner** | **本轮补齐** |
| 4 | `docs/version-pins.md` S0 相关项无 `[U]` | 双方 | 已重界定成立（4 处 `[U]` 全在 S1 段落） |

**附带验收**：`Pin SDK/NDK` step 以 0 退出；`ANDROID_ROOT=/usr/local/lib/android/sdk`；
`source.properties` 校验通过并打印 `Pkg.Revision`；日志无 `Broken pipe` 字面量；
`android-check` artifact 存在且 step 8 不再 skipped；git 无无关 mode change。

### 如实保留的限制
- 构建宿主是 x86_64 runner；官方 Android SDK/NDK 无稳定 linux-aarch64 构建（r31-beta1 才有 alpha）。
- 真机 adb / Shizuku 授权 S1 装机前再给，不阻塞 S0。
- `cargo fmt --check` 有一批**原有**差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`），
  与源码包无关；按纪律不改业务代码掩盖。
- `skipped` / `info` 不算 `pass`；G5-3 留 S3，四证工具在出包轮次。

### 下一轮唯一变量（S0 4/4 全过后才启动）
**S1：最小 Android 壳能装**（`tauri android init` 仅一次、`capabilities/android.json`、
`bundle.android` minSdk 24 / targetSdk 36、log 插件 7 tag、`features.toml` 骨架、同一 workflow 加出包 job）。

---

## 五、挂接坐标
`S0/v4 / Δ-10,Δ-06 / G0,G1,G4,G5 / DR-01,DR-03 / INV-08 / R-01`
