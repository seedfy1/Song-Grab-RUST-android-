# music-dl-sidecar-rs

`music-dl-sidecar`（Go）的 Rust 重写：7 源 stdio CLI + `playlist-link` + `search-server`。

- **不改对外契约**：24 个命令、统一信封、退出码 0/2/3/4/5/6、cookie 只走路径/环境变量、空列表输出 `[]`、`source,omitempty`、错误文本遮罩口径全部与重写前一致。
- **生产装配口径（2026-12-29 本地复核修订）**：主程序 `src-tauri` 生产多源装配**保留现行 `StdCommandRunner` 子进程 + 编译期 `include_bytes!` 内嵌多源引擎字节并运行时释放**。原因是本 crate 内容层 `endpoints.json` 默认全空（联网命令会恒返回 `generic/3`），若把生产切到进程内 `InProcessRunner` 会导致 5 个多源不可用（违反 Strangler Fig 按能力就绪逐项切换原则）。进程内调用接口 `cli::run_in_process` 保留在 crate 内供测试与后续适配完成后切换使用。
- **Go 基线已冻结为 `../fixtures/go_baseline.json`**：原 `music-dl-sidecar/` 目录（21 条目、11 个 `.go`）已从源码目录移除，逐字真原文、SHA-256 与结构化事实由单一 golden fixture 承载；`../src-tauri/binaries/music-dl-sidecar-x86_64-pc-windows-msvc.exe` 继续作为主程序内嵌引擎编译输入，运行时由 `embedded_sidecar.rs` 正常释放，因此 7 源搜索/音质/解析功能不变。

## 构建与运行

```bash
cd music-dl-sidecar-rs
cargo test
cargo build --release
./target/release/music-dl-sidecar sources
./target/release/music-dl-sidecar search --source netease --keyword 晴天 --limit 3
./target/release/music-dl-sidecar search-server     # 常驻：stdout 第一行 PORT:<port>
./target/release/playlist-link sources --json
./target/release/playlist-link detect --json 'https://music.163.com/#/playlist?id=123'
./target/release/playlist-link parse --json --source migu 123456789
```

## 模块对应表

| Rust | 重写前 Go |
|---|---|
| `src/contract.rs` | `internal/contract/contract.go` |
| `src/registry.rs` + `quality_options.json` | `internal/registry/registry.go` |
| `src/quality.rs` | `internal/registry/quality.go` |
| `src/linkrules.rs` | `internal/linkrules/rules.go` + `detect.go` |
| `src/providers.rs` + `endpoints.json` | `registry.Client` 与 music-lib 音源客户端 |
| `src/commands.rs` | `cmd/music-dl-sidecar/commands.go` |
| `src/search_server.rs` | `cmd/music-dl-sidecar/search_server.go` |
| `src/cli.rs` + `src/main.rs` | `cmd/music-dl-sidecar/main.go` |
| `src/bin/playlist_link.rs` | `cmd/playlist-link/main.go` |

## 能力边界（如实标注）

- **已重写且可逐条静态核对**：信封/退出码/分类、24 命令分派、7 源与 5 组扫码源、能力位差异、音质阶梯纯逻辑、7 源链接规则（正则、canonical、Evidence、Note）、`search-server` 契约、cookie 与 flag 口径。见 `tests/equivalence_static.py`（38 条断言）与 `tests/equivalence_behavior.py`（56 项结构化/Golden 护栏）。
- **端口化而非复制上游协议**：Go 侧音源内容层来自 `music-lib`（`go.mod` 引用，源码不在包内，文档已注明「未实机联网验证」）。Rust 侧把内容层收敛为可替换的 `Client` 端口：`endpoints.json` 声明端点并由 `MusicLibClient` 真实读取（按通用 JSON 契约解析 `songs` / `playlists` / `options` / `url` / `text`），未配置时返回与「上游网络失败」同口径的 `generic/3`，**不伪造歌曲/歌单数据**；接入等价 Rust 音源实现可填端点表或经 `providers::set_provider_factory` 注入。`quality_options.json` 的档位数值同样需在具备上游源码的环境复核。**这是当前重写与 Go 侧用户可见效果的最大落差**：端点表默认全空，5 个 sidecar 源的联网命令恒失败，需在具备上游协议/开放网络的环境补实后再做实机烟测。
- **许可**：本包新增/改写部分 MIT；上游 `go-music-dl` / `music-lib` 为 AGPL-3.0，包根 `../LICENSE-UPSTREAM-AGPL-3.0.txt` 与 `../LICENSE-UPSTREAM-MIT.txt` 必须同时保留并遵守 AGPL-3.0 义务。
- **运行形态边界**：`cli::run_in_process` 覆盖 23 个信封命令；`search-server` 是常驻本地 HTTP sidecar，由本 crate 编译出的 `music-dl-sidecar search-server` 独立二进制提供（stdout 首行 `PORT:<port>`）。
- **已在本机实测通过（2026-12-29）**：原外部提交存在 8 处 Rust 编译错误（测试目标重复计为 15 条）、多处 Clippy 告警与 4 处写错的单测断言（详见 `docs/REWRITE.md` 第 3 节），经最小修复后离线 `cargo test --offline` **58 passed / 0 failed**、`cargo clippy --all-targets --offline -- -D warnings` **0 告警**、`cargo doc --offline --no-deps` 通过；`tests/equivalence_static.py` 与 `tests/equivalence_behavior.py` 全绿。实机联网音源查询因端点表未配置未测（如实标注）。端点接线证据见 `endpoint_evidence.json` 与 `docs/音源端点接线依据.md`（当前代次已作为生产装配的进程内 crate，详见包根 `docs/原生内嵌切换说明.md`）。
