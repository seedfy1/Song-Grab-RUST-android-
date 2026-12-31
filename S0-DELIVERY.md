# feiyu-android-S0-v1 交付说明（四件套）

> 交付说明文件名用 ASCII，避免 zip 跨工具解包出现中文名乱码（包2 既有教训）；正文仍为中文。
> 轮次：**S0 / v1**（合并版 S0 12 项 + TLS 口径修正）
> 分工：我出源码包（本 zip）；你编译 + 开窗验收断言盲区（`工作分工_源码包与开窗验收.md`）。
> 解包方式：把包内文件**按相对路径覆盖到源码根**（`cp -a feiyu-android-S0-v1/. <源码根>/`），新增目录不影响既有文件。

---

## 一、变更文件清单

### 修改（5）
| 文件 | 改动 |
|---|---|
| `src-tauri/Cargo.toml` | `ureq 2` feature `native-tls` → `tls`(rustls)，加 TLS 口径注释 |
| `src-tauri/Cargo.lock` | 重新解析：移除 `native-tls` / `openssl*` / `schannel` / `security-framework*`，补 rustls 链；**tauri 保持 2.13.1** |
| `music-dl-sidecar-rs/Cargo.toml` | `["json","native-tls"]` → `["json","tls"]` |
| `music-dl-sidecar-rs/Cargo.lock` | 同上，openssl 链清零 |
| `tests/test_m3_prefetch_static.py` | A5 断言从硬编码 `native-tls` 改为 rustls 口径 + 反向断言（只禁依赖声明、不禁注释），保留"零新增 crate"语义 |

### 新增（30）
- **契约（Δ-06）**：`contracts/feiyu.toml`、`contracts/README.md`、`contracts/generated/` 6 份生成物
- **脚本（7）**：`scripts/gen-contracts.sh`、`gate.sh`、`check-android-target.sh`、`diag-bundle.sh`、`inject-build-id.sh`、`bootstrap-rust.sh`、`quick-feedback.sh`
- **docs**：`version-pins.md`、`layer-map.md`、`event-schema.md`、`error-codes.md`、`dependency-policy.md`、`runbooks/RUNBOOK-TEMPLATE.md` + 6 个错误码 runbook
- **ADR（Δ-13，7 篇）**：`docs/decisions/0001`~`0007`
- **策略 / CI**：`deny.toml`、`deny.exceptions.md`、`.github/workflows/android.yml`
- **本说明**：`S0-DELIVERY.md`

---

## 二、改动说明 + 归因假设

**本轮唯一变量：TLS / 依赖口径（Δ-10），不动任何业务逻辑、不动 `l5/commands.rs`。**

- **实证**：原 `cargo check --target aarch64-linux-android --locked` 以 `openssl-sys 0.9.119: Could not find directory of OpenSSL installation` 失败；依赖链 `ureq 2.12.1 → native-tls 0.2.18 → openssl-sys`。切 rustls 后失败收敛为 `cc-rs: failed to find tool "aarch64-linux-android-ar"`，即只剩 NDK clang/ar 接线（v4 R-01 的预期）。
- **归因假设**：Android 交叉编译不需要、也不应带 arm64 OpenSSL sysroot；rustls + 编译期内嵌根集是更轻且与 `network_security_config.xml` HTTPS 口径一致的路径。
- **连带**：A5 是**过时断言**（要求保留 native-tls 行），与上一轮清理 Q29~Q39 同类；反转后桌面 39 项等价性不回归（已实测）。
- **如实修正**：此前资料写"ureq 3 默认 rustls + ring"不准确，本仓实际是 ureq 2.12.1 + native-tls；见 `docs/dependency-policy.md`。

---

## 三、你要执行的命令

```bash
# 0) 环境（按 docs/version-pins.md 回填 [U] 后）
export JAVA_HOME=... ANDROID_HOME=... NDK_HOME=...
source scripts/quick-feedback.sh          # Δ-11 快速反馈（可选）

# 1) 契约与门禁（不依赖 Android 工具链）
bash scripts/gen-contracts.sh
bash scripts/gate.sh G0 G1 G4 G5 > gate.json       # 贴这份 JSON 摘要
FEIYU_FULL_GATE=1 bash scripts/gate.sh G1          # 你侧有 rustfmt/clippy/pkg-config 时跑完整 G1

# 2) 交叉编译探针（DR-03 自动按 NDK 版本分支）
NDK_HOME=$NDK_HOME bash scripts/check-android-target.sh

# 3) 桌面回归（你侧）
python3 music-dl-sidecar-rs/tests/equivalence_static.py   # 39 项
python3 tests/test_build_gate_static.py                    # 19 项
python3 tests/test_rust_sidecar_static.py                  # 14 项
python3 tests/test_m3_prefetch_static.py                   # A5 新口径

# 4) 诊断包（S1 出包后）
bash scripts/diag-bundle.sh <apk> <out.zip>
```

**S1 起**才做 `tauri android init`（仅一次）与 `tauri android build`；S0 不需要出包。

---

## 四、本轮验收清单（打勾项）

| # | 验收 | 归属 | 我侧自检结果 |
|---|---|---|---|
| 1 | `gen-contracts.sh --check` 返回 `CONTRACTS_OK: 6` | 双方 | ✅ |
| 2 | `gate.sh G0 G1 G4 G5` 无 fail | 双方 | ✅ 15 pass / 0 fail / 9 skipped+info |
| 3 | 等价性 **39 PASS / 0 FAIL** | 双方 | ✅ |
| 4 | 编译期门禁 19 项、Rust 装配 14 项全过 | 双方 | ✅ |
| 5 | A5 新口径（rustls、禁 native-tls 声明、零新增 crate） | 双方 | ✅ 34 PASS / 0 FAIL |
| 6 | `cargo check --target aarch64-linux-android` 在**你的 NDK clang** 下过 | **你** | ⏳ 需 `NDK_HOME` |
| 7 | `FEIYU_FULL_GATE=1` 的 fmt/clippy 在编译侧过 | **你** | ⏳ 我侧缺 pkg-config/gtk；原码另有既有 fmt diff（`src-tauri/src/lib.rs:516`） |
| 8 | `docs/version-pins.md` 的 `[U]` 回填完毕 | **你** | ⏳ 需 JDK/NDK/SDK/Gradle 实际钉值 |
| 9 | `docs/layer-map.md` L0–L3 职责各一句 | **你** | ⏳ 不阻塞 S1 |
| 10 | G5-6 真机 `diag-bundle.sh` 冒烟 | **你（开窗）** | ⏳ S1 出包后 |

### 我侧自检的限制（如实）
- `minimal` 工具链 + USTC 镜像能跑静态门禁与交叉编译解析；**无 NDK、无 pkg-config/gtk、无真机/KVM**，所以第 6/7/10 项在你侧。
- 原源码树存在**既有** `cargo fmt --check` 差异（`src-tauri/src/lib.rs` 附近），与本包改动无关；完整 G1 会把这项暴露出来，请如实回贴而不要改业务代码掩盖。
- G5-3（符号归档）本就是 S3 CI 起的检查，本轮记 `info` 不算漏项。

### 下一轮唯一变量
**S1：最小 Android 壳能装**（`tauri android init` 仅一次、`capabilities/android.json`、`bundle.android` minSdk 24 / targetSdk 36、log 插件 7 tag、`features.toml` 骨架、CI 缓存）。
请按 v3 工单模板回交：`build_id` / `trace_id` / `diag_bundle` / `error_code` + `gate.json` 摘要 + 冷启动现象。

---

## 五、挂接坐标
`S0 / Δ-01~14 / G0-G5 / DR-01,02,03 / INV-04,10 / C-01,02,05,06 / ADR-0001~0007 / R-01,R-10 / error_code=FEIYU_TOOLCHAIN_NDK_AR_MISSING`
