# Rust 重写说明与等价性边界

## 1. 重写范围

用户要求「把这里面调用 GO 工具以及 GO 工具的部分用 RUST 重写」。据此拆成两侧：

1. **GO 工具本身**：原 `music-dl-sidecar/` 的 11 个 Go 文件（现已冻结于 `fixtures/go_baseline.json`）（24 命令 stdio CLI、常驻 `search-server`、`playlist-link` 工具、注册表、音质阶梯、链接规则、契约/退出码）全部以 Rust 重写为 `music-dl-sidecar-rs/`。
2. **调用侧说明（2026-12-29 本地复核修订）**：Rust 进程内调用接口 `cli::run_in_process` 已在本 crate 实现并通过测试；但**主程序 `src-tauri` 生产装配链（`music_dl_sidecar.rs` + `embedded_sidecar.rs` + `lib.rs`）保留现行「编译期 `include_bytes!` 内嵌引擎字节 → 运行时释放 → `StdCommandRunner` 起子进程 → stdio 信封通信」**，因为本 crate 内容层端点表全空，切换生产会导致 5 源联网功能失效。待上游协议适配补齐并实机烟测通过后，再按 Strangler Fig 模式逐项切换。

未改动：`MusicDlSidecar::call()` 的参数拼装与信封解析、`AppError::sidecar(code)`、`SIDECAR_SEMANTICS`、`l3/failure.rs` 分类、`l4/fallback.rs` 分支、L5 命令注册、前端 JS/CSS、cookie 文件布局（`source_cookies.json` / `netease_cookie.txt` / `cookies.txt` 分离）。

## 2. 逐项等价口径

| 项 | 重写前 | 重写后 |
|---|---|---|
| 命令数 | 24（23 信封 + `search-server`） | `COMMANDS: [&str; 24]` 同序 |
| stdout | `json.NewEncoder(os.Stdout).Encode(env)` 一行 + HTML 转义 | `serde_json::to_string` + `escape_html_json`（`\u003c/\u003e/\u0026/\u2028/\u2029`）+ 换行 |
| stderr | 仅诊断 / flag 报错 | 同 |
| 退出码 | 0/2/3/4/5/6，与 `error.exit` 一致 | 同表，常量逐码一致 |
| 错误分类 | `quality`+`unavailable\|unsupported`→4；业务非零码/`vip`/`login`/`copyright`→5；其余 3 | `classify` 同口径，含 `-412/-352/-799/-460/460` 与 4 种 `code` 前缀 |
| 错误遮罩 | `Sanitize` 按字段遮罩 cookie/token/secret/password | `sanitize` 同关键词、同分隔符/终止符集合 |
| 音源 | 7 源 `sort.Strings` 稳定顺序 | `names()` 同序 |
| 扫码源 | 5 个（含 `qq_wx`） | `QR_SOURCES` 同集合 |
| 能力位 | 6 类接口断言；album 缺 bilibili、recommend 缺 migu/joox/bilibili | `has_capability` 同差异，`capabilities` 同顺序 |
| 音质阶梯 | 7 个纯函数，`ChoicesFor` 单一档位表来源 | 同名 snake_case 7 函数，`choices_for` + `quality_options.json` 单一来源 |
| 链接规则 | 16 条 `_VALID_URL` 模式 + shareURL，Evidence/Note 逐字 | 同序同串，`regex` crate（RE2 语义） |
| `search-server` | `PORT:%d`、仅 GET、400/405、并发多源、静默跳过、source+name 排序、CORS、7 字段 song、30s/60s | 独立 CLI 形态同契约（`TcpListener` + `thread::scope`）；**进程内 `run_in_process` 形态不提供该常驻命令** |
| cookie | 环境变量打底 → `--cookie-file` 覆盖（sidecar CLI）；`playlist-link` 反之 | 两侧顺序各自保持 |
| 调用侧 | `Command::new` + 30s `TIMEOUT_MS` + `taskkill` | crate 内 `cli::run_in_process` 可用；**主程序生产仍走 `Command::new` 子进程调用**，HTTP Agent 超时 connect 10s / read 30s |

## 3. 已验证 / 未验证（信息不足如实标注）

**已验证**
- `music-dl-sidecar-rs/tests/equivalence_static.py`：38 条断言，对照冻结基线 `fixtures/go_baseline.json` 与主程序生产装配事实，本机全通过。
- 原 Go 基线 35 项静态断言已迁移为仓库根 `tests/test_go_baseline_static.py`（从 fixture 读取，断言条件与现行原版一致），连同 `tests/test_exit_code_contract.py`、`tests/test_link_static.py`、`tests/test_embedded_quality_static.py` 等套件在本机全部通过。
- **Rust 工具链实测（2026-12-29 本机）**：`cargo test --offline` 58 passed / 0 failed，`cargo clippy --all-targets --offline -- -D warnings` 0 告警，`cargo doc --offline --no-deps` 通过。原外部提交盲写的 8 类编译错误（`AsCap` 生命周期不匹配、`into_json` 缺 `json` feature、`String` 赋 `&str` 等）、Clippy 告警、以及 4 处不符合 Go 基线的单测期望（`code: -460` 冒号后空格、usage 文本含 `cookie` 子串、`songFor` 无 id 报错、joox 能力位 11 写成 10）均已按 Go 真原文证据修正。
- 三个独立代码审查子代理，2 轮交叉复核（外部提交附带的 `review/round1-*.md`、`round2-*.md`，未随本次源码包收录）。第 1 轮共 40 条发现，逐条裁定后修复了 Go `flag` 单横线/严格 bool、序列化失败空行、`Song.duration` 类型、`endpoints.json` 未生效、坏 JSON 静默降级、`search-server` keep-alive/header 上限、Go 字节编译期门控、`RELEASE_ERR` 死状态等；对 3 条误报（信封 `source` 归一化、空命令先读 cookie、沉浸式档枚举错位）给出 Go 侧源码证据予以驳回，见第 5 节。
- `tests/equivalence_static.py` 扩到 38 条断言，含第 1 轮修复项的回归核对；另增 `tests/equivalence_behavior.py` 的结构化解析 + Golden 对拍护栏。

**未验证 / 需后续补齐**
- `cargo build --release` 发布构建可执行，但实机联网音源查询未测（端点表未配置，见下）。
- `music-lib` 各源线上接口的实际返回、档位表具体数值、扫码登录会话：`endpoints.json` 与 `quality_options.json` 为声明式占位/查表事实源，需在有上游源码与开放网络的环境核对后填实；未配置端点一律返回 `generic/3`，不伪造数据。
- `qq_wx` 微信登录分支、stub 能力的真实数据返回情况：与重写前同样受上游可用性限制。

## 4. 许可

本包新增/改写部分 MIT；上游 `go-music-dl` 与 `music-lib` 为 GNU AGPL-3.0。分发时须同时保留 `../LICENSE-UPSTREAM-AGPL-3.0.txt` 与 `../LICENSE-UPSTREAM-MIT.txt`，并遵守 AGPL-3.0 对上游代码及其衍生部分的义务。


## 5. 第 1 轮审查的误报裁定（有 Go 侧证据）

| 审查发现 | 裁定 | 证据 |
|---|---|---|
| C-01「信封 `source` 未归一化，Go 侧为归一化值」 | 误报 | Go `cmd/music-dl-sidecar/main.go`：`contract.Write(contract.Ok(cmd, opt.Source, data))` 与 `contract.Err(cmd, opt.Source, ...)` 均传**原始** `opt.Source`；Rust `execute` 同样用原始值，dispatch 内部才归一化。已补 `envelope_source_echoes_raw_opt_source_like_go` 单测。 |
| C-02「空命令时先读 cookie 再报 usage」 | 误报 | Go `run()` 在 `len(argv)==0` 时先 `usage` + `contract.Err` 后 return；Rust `run_in_process` 同序。已补 `missing_command_is_reported_before_cookie_load` 单测。 |
| B D-2「沉浸式档枚举语义错位，Go 无 `atmos_51` 常量」 | 误报（命名差异，语义一致） | Go `model.AudioQualityAtmos` 的规范字符串是 `dolby`（别名 atmos/q000/dolby），对应 Rust `AudioQuality::Dolby`；Go `NormalizeAudioQuality` 认识 `atmos_51`/`spatial_51`/`5.1`/`q001` 并归一到 `AudioQualityAtmos51`，对应 Rust `AudioQuality::Atmos51`（已有同口径移植见 `src-tauri/src/l1/netease_resolve.rs::normalize_quality`）。故 `is_netease_immersive_only(Vivid|Dolby)` ≡ Go `{Vivid, Atmos}`；已补枚举对应表注释与单测。 |
| C-07「`json!` 键序与 Go map 不保证一致」 | 误报 | Go `encoding/json` 对 `map[string]interface{}` 按键名排序；`serde_json::Map` 默认 `BTreeMap` 同序；已补 `response_body_keys_are_sorted_like_go_json_map` 单测。 |
| B D-1「默认 client 扩展能力恒 None，`capabilities()` 只出 6 项」 | 误报 | `MusicLibClient` 覆写全部 6 个 `Option<&dyn ...>`，`cap()` 按 `has_capability(&self.source, cap)` 返回 `Some`；已补 `capabilities_match_go_interface_assertions` 逐源长度断言（bilibili/joox=10、migu=11、其余=12）。 |
| C-04「stub 返回空列表而非 unsupported/6」 | 按契约保留 | `docs/CONTRACT.md` §6 与 `CAPABILITY.md` 明确「接口有、数据可能为空壳 stub」；`capabilities()` 是接口能力位，扩展命令返回空 `[]` 与 Go stub 口径一致，改成 `unsupported/6` 反而违背契约。 |
| C-06「`ext`/`bitrate` 为查表推导」 | 按契约保留 | Go `runResolve` 同样调用 `registry.QualityOptionFor` 查表，`docs/CONTRACT.md` §5 已注明是推导值而非服务端元信息。 |

**仍成立的重要边界**：`endpoints.json` 默认全空，5 个 sidecar 源的联网命令恒返回 `generic/3`，用户可见功能与 Go 侧不等价。这一点已在 README 与本节升级为「能力声明」，不是伪装成已完成；需要 music-lib 上游协议与开放网络才能补实。

## 6. RUST 全面重写（承接第 2 轮审查）

范围与第 1 节相同，但把「接口契约等价」推进到「完整 Rust 实现路径」：

| 层 | 重写前（本报告第 1 轮时） | 全面重写后 |
|---|---|---|
| Go 工具 | 11 个 Go 文件保留作行为基线、运行路径已切 Rust | 11 个 Go 文件**冻结为 golden fixture、原目录删除**；调用侧 crate 内 `cli::run_in_process`、内容层 `MusicLibClient`、CLI 与 `search-server` 代码已写；**主程序默认生产装配仍走内嵌引擎子进程（见第 1 节修订说明）** |
| 分发二进制 | 根 `music-dl-sidecar-embedded.exe` 运行态副本 + `binaries/` 编译期输入 | 仓库根冗余 `music-dl-sidecar-embedded.exe` 副本已移除；`src-tauri/binaries/` 下字节继续由 `embedded_sidecar.rs` 内嵌并在运行时释放供子进程调用 |
| 内容层 | 端口骨架 + 空壳 stub | 纯 Rust 内容层：`endpoints.json` 真实解析 → `MusicLibClient` 用 `ureq` 发通用 JSON 契约请求 → `parse_songs` / `parse_playlists` / `parse_quality_options` 结构化解析；坏结构报错不伪装空结果；`set_provider_factory` 可注入等价 Rust 实现 |
| 数值与契约 | `--limit/--page` 用 i32、错误文本自造 | 全链 i64 + `parse_go_int`/`go_parse_int` 对齐 Go `flag.intValue.Set` → `strconv.ParseInt(s, 0, 64)`；错误文本为 Go `NumError` 形态 |
| 验证 | 38 条源码字符串断言 + 三份第 2 轮报告 | 追加 `tests/equivalence_behavior.py`：结构化解析 Rust 声明 + Python 语义复刻 + Golden 对拍（当时 40 PASS，现 56 项），把 C-11 指出的「字符串存在即通过」升级为静态行为级护栏 |

**仍然成立的能力声明（不伪装完成）**：`endpoints.json` 的 7 源 × 4 端点默认全空。原因是上游 `music-lib` 协议源码不在包内、沙盒出口白名单拒绝音源域名；未配置端点时 Rust 内容层返回与「上游网络失败」同口径的 `generic/3`，**不伪造歌曲/歌单数据**。这是当前与 Go 侧用户可见效果的最大落差，已在 README「能力边界」与本节登记；需具备上游协议与开放网络的环境填实端点后做实机烟测。`quality_options.json` 档位数值同理需复核。

**验证状态（2026-12-29 更新）**：`cargo test --offline`（58 项）与 `clippy -D warnings` 已在本机真实编译运行通过；`equivalence_behavior.py` 为 Python 复刻护栏，已单独跑通。真机 HTTP 音源查询未跑（端点表全空）。
