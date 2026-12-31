# Go 编译 sidecar 重写为 Rust 说明

> **代次标注**：本文为历史代次（重判修复版）记录，其「包内 songgrab.exe 是重写前构建」等陈述不指向当前包。当前代次已切到 Rust 进程内实现、包内不含任何 exe，现行事实见 `docs/原生内嵌切换说明.md` 与 `docs/交付校验.md`。

## 做了什么

用户给的完整产品包里，`src-tauri/binaries/music-dl-sidecar-x86_64-pc-windows-msvc.exe`（13,508,608 B，Go 编译）被 `embedded_sidecar.rs` 的 `include_bytes!` 编进 `songgrab.exe`（实测该 13.5 MB 字节在成品内偏完整逐字存在），运行期先写 `.part` 再原子改名自释放，随后 `StdCommandRunner` 起子进程、以 stdio 一行 JSON 信封通信。

本轮把这条链**整体重写为 Rust 进程内调用**：

| 层 | 重写前 | 重写后 |
|---|---|---|
| 内容/CLI | Go 编译 exe | `music-dl-sidecar-rs`（7 源 stdio CLI、`playlist-link`、`search-server`、`MusicLibClient`） |
| 调用侧 | `StdCommandRunner` + `Command::new` 子进程 | 新增 `l1/rust_sidecar_runner.rs` 的 `InProcessRunner`，实现同一 `CommandRunner` 端口，调 `cli::run_in_process` |
| 编译期字节 | `include_bytes!` 13.5 MB | 删除，Go 编译 exe 与 `src-tauri/binaries/` 目录一并删除 |
| 运行期释放 | `.part` 原子改名、逐字节复用校验 | 删除（不保留永不调用的死代码） |
| 装配标识 | 释放出的 exe 路径 | `rust://music-dl-sidecar-rs`（`ensure_program()` 只返回标识，`InProcessRunner` 忽略 program 入参） |
| 平台 | 仅 x86_64-pc-windows-msvc | 跨平台，不依赖程序目录写权限 |

`MusicDlSidecar::call()`、统一信封、退出码 0/2/3/4/5/6、`AppError::sidecar(code)` 映射、cookie 只传路径、`FakeRunner` 注入测试**逐字不变**；`StdCommandRunner` 仅保留给独立 CLI 部署形态。`src-tauri/Cargo.toml` 链接 `music-dl-sidecar-rs`，`l1/mod.rs` 注册新 runner。

## 社区依据

| 资料 | 取用 |
|---|---|
| Martin Fowler **Strangler Fig** / Tauri Sidecar 模式 | 上一代次因内容层未就绪而保留子进程；本轮按用户指令执行切换，切换后如实登记能力落差，不伪装就绪 |
| Pact Docs 契约重放 | 统一信封/退出码契约由 `test_exit_code_contract.py`、`equivalence_static.py` 持续重放 |
| Bazel Hermeticity / Test Encyclopedia | 不再依赖运行期自释放的外部产物；输入全部为包内已声明源码，测试只访问声明输入 |
| SLSA v1.1 Provenance / Reproducible Builds | 无编译期二进制字节注入，构建输入可枚举、产物可复现 |
| Docs-as-Code | 装配、能力边界、放行文档与断言同批同步 |

## 必须先看的能力落差（不伪装完成）

`music-dl-sidecar-rs/endpoints.json` 的 **7 源 × 4 端点 = 28 项全为空串**。Go 侧各源 API 由 `music-lib` 客户端内部持有，上游协议源码不在包内、沙盒出口白名单拒绝音源域名，因此**不能猜着填端点**。当前 `MusicLibClient` 在未配置端点时返回与「上游网络失败」同口径的 `generic/3`，不伪造数据。

后果：B站与网易仍走纯 Rust 内置实现；其余 **5 个 sidecar 源（qq / kugou / kuwo / migu / joox）的搜索、取链、歌词、歌单在进程内形态下暂不可用**，比上一代次的 Go 引擎子进程形态是可见能力回退。

接线路径（二选一，需具备上游协议与开放网络）：
1. 按真实接口填 `music-dl-sidecar-rs/endpoints.json` 与 `quality_options.json`；
2. 经 `providers::set_provider_factory` 注入等价 Rust provider 实现。

## 包内 `songgrab.exe` 的代次

包内 `songgrab.exe`（30,060,544 B）是**重写前构建**：实测逐字包含上述 13.5 MB Go 编译 sidecar 字节（偏移 12397711），运行时仍会走自释放子进程。本环境无 `cargo`/`rustc`/Windows 链接器，**不假装修好、不伪造新 exe**；Rust 进程内形态须本地 `cargo build --release` 后才进入成品。详见 `docs/交付校验.md`。

## 验证与信息不足

新增 `tests/test_rust_sidecar_static.py`（14 项装配/去字节/契约/能力落差门禁），`verify_release.py` 增加清单级 Rust 装配四项读入校验；`equivalence_static.py` Q29–Q32/Q38、`test_embedded_quality_static.py` E4–E10/V3–V5、`test_ui_tauri_static.py` M2/M9/T12、`test_go_baseline_fixture.py` F12b 全部按新代次改写，**没有删或放宽任何检查**。

未编译、未跑 `cargo test`/`cargo clippy`、未 NSIS 打包、未实机运行、未联网烟测；`endpoints.json` 的真实端点、档位数值、扫码登录会话均属**信息不足**，未据此下结论。

## 后续「继续」：接线依据已沉淀，能力仍未补齐

按权威公开资料（pkg.go.dev 的 `music-lib` 包级 source 视图与 README 能力矩阵）整理了 `music-dl-sidecar-rs/endpoint_evidence.json` 与 `docs/音源端点接线依据.md`，把「不知道缺什么」推进到「知道缺什么、去哪找、怎么接」：逐字核实了 5 源共 20+ 条常量（多为 referer 与 toplist 榜单接口），逐包登记 `missing`。**`endpoints.json` 的 28 项仍全空**，因为已核实的 URL 不是 `search`/`playlist`/`lyrics`/`download` 四类端点，且实际调用还需参数构造、签名算法与响应形状——这些仍属信息不足。断言 `tests/test_endpoint_evidence_static.py` 锁住「证据不得被误当可用端点」。真正补齐 5 源联网能力仍需上游逐文件源码与开放网络。

## 后续：隔离重判后的确认项修复（J1 重判 → 回源码裁决 → 修复）

重判确认以下为真并已修，按社区依据落地：

| 项 | 修法 | 依据 |
|---|---|---|
| **扫码链路回归** | `l5/commands.rs` 的 `multi_adapter` 从 `StdCommandRunner` + `linker.extra.program` 改为 `InProcessRunner` + `embedded_sidecar::ensure_program()`，与 `lib.rs` 装配同构；`DefaultQrProvider` 的英文错误串改中文并说明能力未注入 | Strangler Fig：切换时调用侧必须一起切，不得留旧 runner |
| **origin_headers 子串绕过** | 新增 `url_host()` 结构化取 host、`host_matches()` 要求等于或子域后缀（尾点边界），删掉全部 `url.contains("…")` 域名判定；补 2 个 Rust 单测覆盖 5 个绕过 URL | OWASP SSRF / 社区 `sourceCookieHostAllowed` 口径 |
| **回源读错误当 EOF** | `serve_direct_with` 的 `Err` 上抛使连接提前关闭，并校验已写字节数 == 声明 `Content-Length`；非 206 改写成 200 时不再透传 `Content-Range` | RFC 9110 / RFC 7233：不得把截断响应伪装成完整 |
| **accept 假活 / token** | 瞬时 accept 错误 `continue`、永久错误置 `PROXY_DEAD` 并使 `get()` 返回 None；token 混入单调计数与 ASLR 地址（**非 CSPRNG**，属纵深防护） | HTTP server accept loop 惯例 / OWASP 不可预测令牌 |
| **命令数漂移** | `docs/交付校验.md` 的 72/82 统一为 83（实测注册↔属性双向零差集；3 套断言已锁 83） | Docs-as-Code |
| **AGPL 构建指令脱节** | `licenses/BUILD.md` 与 `CORRESPONDING_SOURCE.txt` 补 `fixtures/go_baseline.json` 的 `files` 导出前置步骤 | AGPL-3.0 §6 对应源码可得 |
| **超时语义** | `InProcessRunner` 注释如实登记「30s + taskkill 在进程内形态无等价替代，超时只由 HTTP Agent 承担」，不伪造假超时 | 契约测试不得把降级包装成可用 |

**超时语义（单列）**：`CommandRunner` trait 注释承诺的超时是「到点杀进程返回 `Process{exit:-1}`」，进程内形态没有可杀的子进程；`TIMEOUT_MS=30000` 仍由 `MusicDlSidecar::call` 传入但被 `InProcessRunner` 忽略，实际网络超时只有 `music-dl-sidecar-rs` HTTP Agent 的 connect 10s / read 30s / 整体 30s，端点全空时路径根本不触达。这是**已登记的契约差异**，不是"超时已修好"。

**能力落差补记**：5 源扫码登录与 5 源联网能力同源——`set_qr_factory` 全包无调用点，`DefaultQrProvider` 返回可读中文错误并落到 `generic/3`。本轮修的是「不再 spawn 失败」，**不是**「扫码登录已可用」；真实 provider 仍需上游协议与开放网络，见 `docs/音源端点接线依据.md`。

**交付门禁**：`verify_release.py` 新增 exe 代际判定输出（旧构建明确打印「重写前构建（需 cargo build --release）」），不再让 PASS 与"exe 不可用"含糊并置；放行文档必须显式标注旧代次才计入 PASS。
