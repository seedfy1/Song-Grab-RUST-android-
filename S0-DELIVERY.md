# feiyu-android-S0-v2 交付说明（四件套 · S0 收尾）

> 文件名用 ASCII，避免 zip 跨工具解包出现中文名乱码（包2 既有教训）；正文为中文。
> 轮次：**S0 / v2**（仍是 S0 轮次的收尾，**不是 S1**）。v1 已由执行端跑完，证据 6/7 项通过、缺 1 项。
> 分工：我出源码包；你编译 + 开窗验收断言盲区（`工作分工_源码包与开窗验收.md`）。
> 解包：在已铺好的**断言清理后桌面基线**上覆盖 `cp -a feiyu-android-S0-v2/. <源码根>/`。
> 前提：已有 214 文件基线（sha256 `6e4b51fd…`、目录计数 57/12/14、覆盖前 39 PASS / 0 FAIL、Q39 存在）。

---

## 一、变更文件清单（相对 v1，共 6 个文件）

| 文件 | 改动 | 来源 |
|---|---|---|
| `scripts/check-android-target.sh` | **修 bug**：改为在 `music-dl-sidecar-rs/` 内运行（本仓无根 `Cargo.toml`），去掉 `-p`；NDK 的 `llvm-ar` 与 `aarch64-linux-android*-clang` 一起自动推导并打印 `NDK_AR` / `NDK_CLANG`；缺基线时给明确 FATAL | 执行端发现 1 |
| `.github/workflows/android.yml` | **新增 `android-check` job**（不改原 `gate` job）：ubuntu-latest x86_64、JDK 17、SDK 36 / Build-Tools 36.0.0 / platform-tools、**NDK r28**（确切补丁版本由 `sdkmanager --list` 上游清单倒推，不手写）、跑 `check-android-target.sh`、上传 `android-check.log` | 用户裁决"构建放 GitHub 工作流" |
| `docs/version-pins.md` | §5 重界定 `[U]`：S0 可钉项转 `[F]`（由 CI 代码为证）；Gradle/AGP/Kotlin 与 L0–L3 职责显式移到 **S1 出口** | 执行端"流程矛盾" |
| `docs/dependency-policy.md` | 更正：**ar 与 clang 是同一条 NDK 接线上的两个缺口**，不是把 ar 改成 clang；补执行端 aarch64 宿主的第二阶段实证 | 执行端发现 2 |
| `docs/runbooks/FEIYU_TOOLCHAIN_NDK_AR_MISSING.md` | 同上口径；Triage 加 `NDK_AR`/`NDK_CLANG`、宿主 gcc 前置；Mitigation 去掉 `-p` | 执行端发现 2 |
| `S0-DELIVERY.md` | 本文件，更新为 v2 四件套 | — |

**未动**：`contracts/feiyu.toml`、6 份生成物（真相未变，`CONTRACTS_OK: 6` 应仍成立）、两处 `Cargo.toml`、两份 `Cargo.lock`、`tests/`、7 篇 ADR、`deny.toml`、`gate.sh`、`diag-bundle.sh` 等。

---

## 二、改动说明 + 归因假设

**本轮唯一变量：工具链接线与 CI 通道（S0 出口第 3 项的达成手段）。不碰业务代码、不改契约真相、不 `tauri android init`、不出 APK。**

- **采纳发现 1**：脚本在仓库根跑 `cargo check -p …` 必然失败（`could not find 'Cargo.toml'`），是本包缺陷。改为 `cd music-dl-sidecar-rs` 后运行，cargo-ndk 分支同理。
- **采纳发现 2（但精确化）**：不是"把 `-ar` 更正为 `clang`"，而是**两者都要由 NDK 提供**。我侧首轮先撞 `ar`，你侧 aarch64 宿主装宿主 gcc 解决 `linker 'cc' not found` 后推进到 `clang`——这是同一条接线的不同进度，不是口径冲突。错误码 `FEIYU_TOOLCHAIN_NDK_AR_MISSING` **名称保留**（字典/ runbook 闭环不能为改名而动），内容覆盖两个缺口。
- **归因假设**：TLS 方向已证实无问题（你侧 `openssl-sys` 不在依赖图、rustls 0.23.49 + ring 0.17.14）；唯一剩余阻塞是 NDK clang/ar，交给 x86_64 runner 的 NDK r28 即可闭合。
- **裁决 A/B**：**采纳 A 的精神，但重新界定为 S0/v2 收尾**——不是"出 S1 的 CI"，而是产出端出本包 + 扩展 CI，你 push 到 remote 跑一次补出口第 3 项，4/4 全过后再进 S1。B（带 1 项未过进 S1 且在本机 init）会污染工程，否决。
- **`[U]` 答复（你问的两个选项都不完全照搬）**：**现在由产出端在 CI 里直接钉死可钉项**（JDK 17 / NDK r28 / SDK 36 / 4 target），**不需要你照填**；模板倒推项（Gradle/AGP/Kotlin、L0–L3 职责、targetSdk 36 vs 37）**保留 `[U]` 并显式移到 S1 出口**消解。S0 出口第 4 项口径随之改为"S0 相关项无 `[U]`；S1 模板项挂 S1 出口"。

---

## 三、你要执行的命令

```bash
# 0) 覆盖本包（基线与 S0/v1 已在源码根上）
cp -a feiyu-android-S0-v2/. <源码根>/

# 1) 本地静态门禁（本机 aarch64 可跑，无需 NDK）
bash scripts/gen-contracts.sh --check               # 期望 CONTRACTS_OK: 6 generated artifacts in sync
bash scripts/gate.sh G0 G1 G4 G5 > gate.json        # 工单贴这份 JSON 摘要
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 PASS / 0 FAIL
python3 tests/test_build_gate_static.py ; python3 tests/test_rust_sidecar_static.py
python3 tests/test_m3_prefetch_static.py

# 2) 本地探针（预期仍失败在 NDK clang，属已知边界，用来确认脚本不再报 Cargo.toml 缺失）
bash scripts/check-android-target.sh
#    期望：打印 DR03_PATH / NDK_AR / NDK_CLANG，且【不再】出现 could not find 'Cargo.toml'

# 3) 补 S0 出口第 3 项：push 到 GitHub remote（token 待你给），跑 android.yml 的 android-check job
#    x86_64 runner 上装 NDK r28 并在 NDK clang 下跑 cargo check --target aarch64-linux-android
#    回交 android-check.log 与 gate.json
```

**S0 不出 APK、不 `tauri android init`**；init 与首个 APK 是 S1 的事，且必须在 x86_64 runner / 有 SDK-NDK 的环境做。
`RUSTFLAGS` 只在 **NDK ≤ r27** 用**环境变量**设，绝不写 `.cargo/config.toml`；r28+ 编译侧默认 16KB 对齐，打包侧 `zipalign -c -P 16` / `check_elf_alignment.sh` 仍是另一件独立的事（S4）。

---

## 四、本轮验收清单（S0 出口 4/4）

| # | 出口条件 | 归属 | v1 执行端结果 | v2 期望 |
|---|---|---|---|---|
| 1 | G0 全过（4 target + deny check） | 双方 | ✅ 16 pass / 0 fail / 8 skipped+info | 保持 |
| 2 | G1 基线 39/0 + 14/14 + 19/19 + 生成物无漂移 | 双方 | ✅ 四套逐份取数全过、`CONTRACTS_OK: 6` | 保持 |
| 3 | `cargo check --target aarch64-linux-android` 在 NDK clang 下过 | **你（CI runner）** | ❌ 未过 | **本轮补齐** |
| 4 | `docs/version-pins.md` S0 相关项无 `[U]` | 双方 | ❌ 流程矛盾 | **本轮重界定后成立** |

**附带的脚本修复验收**：`check-android-target.sh` 不再出现 `could not find 'Cargo.toml'`；`cargo-ndk` 分支同样成立。

### 如实保留的限制
- 官方 Android SDK/NDK **无 linux-aarch64 构建**（你实测 404），本机手机永远出不了 APK；必须用 GitHub x86_64 runner。
- 真机 adb 尚未就绪（Shizuku 未运行），**S1 装机前需你授权**，不阻塞 S0。
- `cargo fmt --check` 有一批**原有**差异（`l0/config.rs:9`、`:63`、`l0/dto.rs:148`、`lib.rs:516`），与本包无关；按纪律不改业务代码掩盖。
- `gate.sh` 里 `skipped` / `info` 不算 `pass`；G5-3 留 S3，四证工具在你侧。

### 下一轮唯一变量（S0 4/4 全过后才启动）
**S1：最小 Android 壳能装**（`tauri android init` 仅一次、`capabilities/android.json`、`bundle.android` minSdk 24 / targetSdk 36、log 插件 7 tag、`features.toml` 骨架、CI 缓存）。届时产出端出 `feiyu-android-S1-v1.zip` 与 S1 的出包 CI。

---

## 五、挂接坐标
`S0/v2 / Δ-10,Δ-06 / G0,G1,G4,G5 / DR-01,DR-03 / INV-08 / R-01 / error_code=FEIYU_TOOLCHAIN_NDK_AR_MISSING`
