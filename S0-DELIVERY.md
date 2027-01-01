# feiyu-android-S0-v5 交付说明（四件套 · S0 收尾修订）

> 文件名用 ASCII，避免 zip 跨工具解包出现中文名乱码；正文为中文。
> 轮次：**S0 / v5**（仍是 S0 收尾，不是 S1）。以本包为唯一基线。
> 解包：在已铺好的**断言清理后桌面基线**上覆盖 `cp -a feiyu-android-S0-v5/. <源码根>/`。
> 前提：214 文件基线（sha256 `6e4b51fd…`、目录计数 57/12/14、覆盖前 39 PASS / 0 FAIL、Q39 存在）。

---

## 一、变更文件清单（相对 v4，共 2 个文件）

| 文件 | 改动 | 来源 |
|---|---|---|
| `.github/workflows/android.yml` | **仅 `android-check` job**：删 `RUSTC_WRAPPER: sccache` / `SCCACHE_GHA_ENABLED: "true"` 两项 env，删 `mozilla-actions/sccache-action@v0.0.6` step；`Android cross check` step 加 3 行**只读诊断**（不改脚本） | 工单 S0/v4 · run 53066824120 |
| `S0-DELIVERY.md` | 本文件，更新为 v5 四件套 | — |

**未动**：`gate` job 全部配置（含 sccache，它不调 rustc、已验证成功）、`check-android-target.sh`、
`contracts/`、6 份生成物、两处 `Cargo.toml`、两份 `Cargo.lock`、`tests/`、其余 `scripts/`、
`docs/`、7 篇 ADR、`deny.toml`、`gate.sh`、桌面业务源码。
**权限位沿用 v4**（0644 / `scripts/*.sh` 0755），不引入新的 mode 摩擦。

---

## 二、改动说明 + 归因假设

**本轮唯一变量：去掉 `android-check` 的 sccache GHA 缓存接线，让 cargo 第一次真正跑起来。**
不碰业务代码、不改契约真相、不 `tauri android init`、不出 APK。

- **采纳执行端归因**：sccache 0.23.0 的 ghac 后端请求
  `artifactcache.actions.githubusercontent.com/.../_apis/artifactcache/cache`（legacy v1 REST）
  拿到 400 + HTML `Our services aren't available right now`，**sccache 启动即挂，cargo 一步没跑**。
  attempt 1/2 同错 = 确定性失败；GitHub Status 正常、gate job `Cache restored successfully` =
  Actions 缓存服务本身可用，坏的是 sccache 的 ghac 后端，与本包源码/脚本/NDK 配置无关。
- **选彻底去掉，不选 `SCCACHE_GHA_ENABLED: "false"` 保留 sccache**：后者仍需装 sccache 二进制，
  且单 job 内本地磁盘缓存对首次 `cargo check` 命中率极低，多留一个失败面。`rust-cache@v2`
  的 `workspaces: music-dl-sidecar-rs` 保留（已生效），target 缓存仍可 restore，速度可接受。
- **`gate` job 不动**：它只跑 Python 门禁与 `gen-contracts.sh`，不调用 rustc，sccache-action
  在其日志里是 `Cache restored successfully`，改它属于无收益的额外变量。
- **只读诊断（非行为变更）**：step 8 先把 `NDK_HOME` 与 `source.properties` 的
  `Pkg.Revision` 原始行写进 `android-check.log`，再追加脚本输出。用于核对下一节的矛盾信号，
  不改变任何执行路径，符合"没有证据就只给埋点"的纪律。

### 一个已观察、本轮**不修**的矛盾信号
工单日志出现 `DR03_PATH=NDK<=r27 (需 RUSTFLAGS 链接器标志)`，而实际
`PINNED_NDK=28.2.13676358`、`Pkg.Revision = 28.2.13676358`。按
`scripts/check-android-target.sh` 的判定逻辑（`grep -m1 '^Pkg.Revision'` → `tr -dc '0-9.'`
→ `cut -d. -f1` → `-ge 28`），本应打印 `NDK>=r28`；打印 r27 说明 `NDKREV` 解析为空，
**疑似 `source.properties` 的 `Pkg.Revision` 行有前导空格或 BOM/CR 导致 `^` 锚点不命中**。

**本轮不修的理由（重要）**：`cargo check` **不链接**，`RUSTFLAGS` 里的
`-C link-arg=-Wl,-z,max-page-size=16384` 对 check 结果没有影响；且 NDK r28 编译侧本就默认
16KB 对齐，重复指定同值也无害。为守住 INV-08「每轮只改一个变量」，把它留到
**S1 真正出包（发生链接）之前单独一轮**修判定并补 G5 证据。若 v5 的
`DIAG_PKGREV_RAW` 证实是行首格式问题，下一轮按 `grep -m1 '^[[:space:]]*Pkg\.Revision'`
+ `sed` 提取修，仍不动业务逻辑。

---

## 三、你要执行的命令

```bash
cp -a feiyu-android-S0-v5/. <源码根>/

bash scripts/gen-contracts.sh --check               # CONTRACTS_OK: 6 generated artifacts in sync
bash scripts/gate.sh G0 G1 G4 G5 > gate.json
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py

git add -A && git commit -m 'S0/v5: drop sccache GHA backend from android-check so cargo can actually run' && git push
```

CI 两个 job：`gate`（`gate-summary/gate.json`）、`android-check`（`android-check/android-check.log`）。
回交工单贴：`android-check.log` + `gate.json` + 新 commit hash + CI run id。

**判据**：`ANDROID_CHECK_EXIT=0`，且出现 `NDK_TOOLCHAIN` / `NDK_CLANG` / `PINNED_NDK`；
日志里第一次出现真正的 cargo 编译输出（`Compiling ...` / `Finished`），
不再出现 `sccache: error: Server startup failed`、`Our services aren't available right now`、
`service: ghac`。顺带贴 `DIAG_NDK_HOME` 与 `DIAG_PKGREV_RAW` 两行。

---

## 四、本轮验收清单（S0 出口 4/4）

| # | 出口条件 | 归属 | v5 期望 |
|---|---|---|---|
| 1 | G0 全过（4 target + deny check） | 双方 | 保持 16 pass / 0 fail |
| 2 | G1 基线 39/0 + 14/14 + 19/19 + 生成物无漂移 | 双方 | 保持 `CONTRACTS_OK: 6` |
| 3 | `cargo check --target aarch64-linux-android` 在 NDK clang 下过 | **CI runner** | **本轮补齐** |
| 4 | `docs/version-pins.md` S0 相关项无 `[U]` | 双方 | 已重界定成立 |

**附带验收**：step 7 保持 v4 全绿；step 8 不再 skipped；`android-check` artifact 存在；
`git diff --summary` 无 mode change；`ring` 的 C/汇编在 NDK clang 下编译通过（这是本轮
第一次被真正验证，此前所有轮次都卡在 cargo 启动之前）。

### 如实保留的限制
- 构建宿主是 x86_64 runner；官方 Android SDK/NDK 无稳定 linux-aarch64 构建（r31-beta1 才有 alpha）。
- 真机 adb / Shizuku 授权 S1 装机前再给，不阻塞 S0。
- `cargo fmt --check` 有一批**原有**差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`），
  与源码包无关；按纪律不改业务代码掩盖。
- `skipped` / `info` 不算 `pass`；G5-3 留 S3，四证工具在出包轮次。

### 下一轮唯一变量（S0 4/4 全过后才启动）
**S1：最小 Android 壳能装**（`tauri android init` 仅一次、`capabilities/android.json`、
`bundle.android` minSdk 24 / targetSdk 36、log 插件 7 tag、`features.toml` 骨架、同一 workflow 加出包 job）。
S1 出包前另插一轮修 `DR03_PATH` 判定（见上节）。

---

## 五、挂接坐标
`S0/v5 / Δ-10,Δ-06 / G0,G1,G4,G5 / DR-01,DR-03 / INV-08 / R-01`
