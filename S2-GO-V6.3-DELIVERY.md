# S2-GO/v6.3 收口说明（四件套 · 唯一变量 = 修 android_log 模块声明落点 E0583）

> 覆盖目标：**Android 侧树根** `/root/w/gh`。
> `unzip -q feiyu-android-S2-GO-v6.3.zip -d <Android 侧树根>/`；内容直接在包根，无顶层前缀。
> **v6 / v6.1 / v6.2 的全部文件、业务代码、脚本、CI、契约一律不动。**

## 一、变更文件清单（2 文件：1 覆盖 + 1 新增）

| 文件 | 类别 | 说明 |
|---|---|---|
| `scripts/add-log-tags.sh` | 覆盖 | **只改模块声明落点相关段 + 注释 + 守卫**；`l0/android_log.rs` 生成模板、三 tag 探针插入逻辑、`log_init()` 接线、TAGS_PRESENT 与 NOTE 结尾逐字不动 |
| `S2-GO-V6.3-DELIVERY.md` | 新增 | 本文件 |

**未动**：`src-tauri/**`（含 v4 接线、已切换的 `lib.rs`/`commands.rs`、现有
`l0/android_log.rs` 与 `l0/mod.rs` —— 由脚本复跑自纠，不覆盖业务文件）、
`tests/**`（含 v6.2 反转的 R01）、`contracts/feiyu.toml` 与 6 生成物、
字典/runbook、`scripts/` 其余全部（含 `switch-to-std-runner.sh`、`gate.sh`、
`pack-cgo-elf.sh`、`verify-v6-apk.sh`、G7/G8/G9/G10）、`.github/workflows/**`、
各交付说明与钉值表、ADR-0008/0009、冻结归档、
`EXEC-AGENT-PROMPT-S2.md`（整体作废）。

## 二、改动说明 + 归因假设

**工单 §6.1/§7 的归因照单采纳，我认账**：v6 的 `add-log-tags.sh` 把文件写在
`src-tauri/src/l0/android_log.rs`，却在 crate 根 `src-tauri/src/lib.rs:7` 插
`pub mod android_log;`。Rust 2018 对 crate 根声明只找 `src/android_log.rs` 或
`src/android_log/mod.rs` → CI `cargo check` 报
`error[E0583]: file not found for module 'android_log'`，
三处 `crate::android_log::*` 探针与 `log_init()` 从未编译过，`tauri android build`
失败、`FATAL: no APK produced`。`TAGS_PRESENT=3/3` 只做文本拼接检查、不编译，
所以本地门禁与产出端自检都没暴露。属**脚本落点缺陷**，不是业务代码/路线/DNS/cgo 问题。

**修法（工单 §8 方案 A，保持 L0 分层）**：
- `src-tauri/src/l0/mod.rs` 幂等增 `pub mod android_log;`
- `src-tauri/src/lib.rs` 把 `pub mod android_log;` 改为 `pub use l0::android_log;`
  （crate 根重导出 → `crate::android_log::core/bridge/playback` 与
  `crate::android_log::log_init()` **三处探针与接线逐字不动**仍解析）
- 脚本内新增 `MODULE_LAYOUT` 守卫：文件在 `l0/` + `l0/mod.rs` 有声明 +
  `lib.rs` 有重导出 + `lib.rs` 无残留 `pub mod android_log;`，四条同时成立才放行

**关键：对真实树是自纠，不要求你手改业务代码**。你的树已跑过 v6 脚本
（`l0/android_log.rs`、`lib.rs` 的 `pub mod android_log;`、三探针、`log_init()` 都在 git 内），
收包后**复跑一次 `bash scripts/add-log-tags.sh`** 就会打印
`LIB_REEXPORT=replaced ...` + `L0_MOD_DECL=added ...` 把落点改对；
幂等，复跑第二次打印 `already` 不重复插。

**§6.1 的疑问，产出端已确认并答复**：`gate.sh` 的 **G0 只查 `cargo --version` /
`rustup target list --installed` / `cargo-deny`**（`scripts/gate.sh:27-34`），
**不编 crate 本体**；所以本地 `gate.sh 16/0/8` 与 CI 门禁步全过都合理，
E0583 只能在 CI 的 `tauri android build` 内 cargo 编译 `songgrab` 时暴露。
这解释了「本地全绿、CI 首编译炸」的机制，不是门禁写漏。

**产出端自检的如实边界（§8 要求的实编我做不到，不伪造）**：
本沙盒**无 rustc / cargo**（`command -v` 均无、`RUSTC_EXIT=127`），
无法跑 `cargo check --manifest-path src-tauri/Cargo.toml` 真编译。
替代证据给了两层，且明确不冒充编译：
1. **Rust 2018 模块解析两态校验**（按解析规则实算）：
   修复前（`lib:pub mod` / `l0` 无声明 / 文件在 `l0/`）→ **E0583**；
   修复后（`lib:pub use l0::android_log` / `l0` 有声明 / 文件在 `l0/`）→ **OK**；
   当前自纠后树 → **OK**。守卫对「未修」态非恒真。
2. 脚本内 `MODULE_LAYOUT` 落点一致性守卫（比 `TAGS_PRESENT` 强）。
**真正的实编证据仍由 CI `go-apk-v6` 的 cargo 编译步给** —— 你收包 push 后，
run 里不再出现 E0583 且出 APK，才算闭环。

**单变量口径**：本轮只修这一处落点；不新增错误码、不改契约真相与生成物
（`CONTRACTS_OK: 6` 保持）、不动 `go-apk-v6.yml`。
工单 §6.2 已通过项全部保留，不重跑、不覆盖。
§7.2 三条非阻断观察（`go-cgo-rebuild.yml` 在 main 误触发 exit 127、
`go-apk-v6.yml` 未显式 setup-*、`go-apk` 与 `android-shell` 同错属连带）
继续登记不动。

## 二b、消歧表

| 易混点 | 裁定 |
|---|---|
| `pub use l0::android_log;` ≠ 改探针 | crate 根重导出，三处 `crate::android_log::*` 与 `log_init()` 逐字不动 |
| 为什么本地全绿 | G0 不编 crate 本体；E0583 只在 CI 出包编译步出现 |
| 本包 vs 真实树 | 本包**不覆盖**业务文件；靠脚本复跑自纠，避免回退 v4 接线与已切换 runner |
| 产出端「实编」 | 沙盒无 rustc/cargo，只给两态模块解析校验 + 落点守卫；**真编译由 CI 给**，不冒充 |
| G10 7/0/4 | 开工包形态守卫，不代表 `SWITCH_OK` / 不代表编译通过 |
| v5 的 7/7 表 | `/data/local/tmp` 直跑 ELF，不是 App 内 7 源 |
| `EXEC-AGENT-PROMPT-S2.md` | 整体作废 |
| 工单 `commit` / `run id` | 本轮未 push 写 `N_A` / `无 CI run` |

## 三、你要执行的命令（按工单 §8 原序）

```bash
unzip -q feiyu-android-S2-GO-v6.3.zip -d <Android 侧树根>/
cd <Android 侧树根>
bash scripts/add-log-tags.sh                  # 期望 LIB_REEXPORT=replaced + L0_MOD_DECL=added + MODULE_LAYOUT + TAGS_OK
bash scripts/gate.sh G0 G1 G4 G5 > gate.json # 16 pass / 0 fail / 8 skipped+info
bash scripts/gate-go-v6.sh > gate-g10.json ; bash scripts/gate-go-v5.sh > gate-g9.json
bash scripts/gen-contracts.sh --check        # CONTRACTS_OK: 6
git add -A && git commit -m 'S2-GO/v6.3: fix android_log module declaration landing (E0583)' && git push
# push 触发 go-apk-v6.yml（可传 cgo_run_id=53216478818）
# 取 go-apk-v6 artifact 的 APK 后：
bash scripts/verify-v6-apk.sh <apk> v6-evidence
adb install -r <apk>
adb logcat -s FeiyuPlayback:* FeiyuCore:* FeiyuBridge:* -d
# 回填 v6-evidence/app-7source.md（App 内触发试搜）
```

`switch-to-std-runner.sh`（`SWITCH_OK`）、`pack-cgo-elf.sh`（`CGO_ELF_PACK_OK`）
已过且幂等，**不必重跑**。`git add -A` 会把脚本自纠产生的
`src-tauri/src/l0/mod.rs` 与 `src-tauri/src/lib.rs` 两处改动一起提交 —— 这是本轮预期产物。

## 四、验收清单

| # | 条件 | 判据 |
|---|---|---|
| 1 | 包形态 | 无顶层前缀；2 文件全 ASCII；v6/v6.1/v6.2 文件 hash 不变 |
| 2 | **落点自纠** | `log-tags.log` 有 `LIB_REEXPORT=replaced` + `L0_MOD_DECL=added` + `MODULE_LAYOUT` + `TAGS_OK`；`lib.rs` 无 `pub mod android_log;`、`l0/mod.rs` 有 `pub mod android_log;`；三探针与 `log_init()` 未变 |
| 3 | 本地门禁 | `gate.sh` 0 fail（16/0/8）、G10 7/0/4、G9 6/0/3、`CONTRACTS_OK: 6`、R01 套件 14/0 |
| 4 | **CI 实编** | `go-apk-v6` success、**no E0583**、出 APK；`CGO_ELF_IN_APK=PASS`、四证、`zipalign -c -P 16`、`check_elf_alignment: ALIGNED`、merged manifest `extractNativeLibs=true` |
| 5 | 真机 | 三 tag 各 ≥1 行（G5-6 成立）；App 内 7 源条数/业务码/耗时 + `FeiyuCore` 的 `call command=... source=...` 证明走了 `StdCommandRunner`；开窗回归 2 条；播放层 4 条仍 N/A（S3） |

**如实边界**：产出端无 Go 工具链、无 NDK、无 rustc/cargo、无真机、无联网，
**不含 cgo ELF、不含 APK、不宣称 CI 实编/三 tag/App 内 7 源已通**；
本包只在模拟树验证自纠与门禁，CI/真机结论由执行端给。
`info` 不算 pass；`skipped`/`info` 均不计入 pass。

我侧自检（完整树 288 文件 + 两态）：
- **修复前态**：v6 脚制造造出 `lib.rs:7 pub mod android_log;`，Rust 2018 模块解析判定 **E0583**（与 CI run 53221118433 原文一致）
- **修复后态**：v6.3 脚本自纠 → `LIB_REEXPORT=replaced` + `L0_MOD_DECL=added` +
  `MODULE_LAYOUT` + `TAGS_PRESENT=3/3` + `TAGS_OK`；幂等复跑 `already`；
  解析判定 **OK**
- **完整真实树模拟**（v4 接线 + `SWITCH_OK` + v6.3 自纠）：
  `CONTRACTS_OK: 6`、G10 **7/0/4**、G9 6/0/3、G8 **7/0/3**、G7 7/0/2、
  `gate.sh G0 G1 G4 G5` **0 fail**（`CODES=8 ADRs=8 MISSING=none`）、
  R01 套件 **14 PASS / 0 FAIL**
- 5 个 v6 系脚本 `bash -n` 过；新脚本 `bash -n` 过

## 五、下一轮唯一变量

**S3 播放层**（同进程 Media3）+ 开窗 4 条播放盲区；独立 `:playback` 仍 P1/S5，不提前混。
v6.3 之后若 CI 报 `__android_log_write` 的 `-llog` undefined symbol、
`go-apk-v6.yml` 因 runner 预装版本差异失败、或 App 内 7 源仍未走
`StdCommandRunner` → **各单列一轮**（分别查链接参数 / 钉 setup-* / 加
`ensure_program()` 诊断日志），不同时改两处；真机冒新错误码单列一轮按 INV-08 + 字典 §3 登记。

## 六、坐标

`S2-GO/v6.3 / L0, L1, L5, CI / INV-08, INV-10 / G1 (+G10, G9, G8, G7, G0 G4 G5) /
ADR-0008, ADR-0009 / build_id=N_A（本轮未 push）/ 不改契约真相`
