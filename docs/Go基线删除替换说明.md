# Go 基线删除与 Rust 重写合并说明（2026-12-29 本机复核版）

## 1. 社区依据与架构取舍
- **Strangler Fig 模式（Martin Fowler）与 Sidecar 模式（Tauri 官方架构）**：新实现按能力就绪逐项替换，未具备完整上游协议的适配器不得直接接管生产流量。本机检查发现外部提交的 `music-dl-sidecar-rs` 内容层 `endpoints.json` 默认全空（5 个多源联网命令恒返回 `generic/3`），却被外部改成主程序默认通过 `InProcessRunner` 进程内调用——直接合并会导致多源搜索/下载全挂。
- 因此本次采用**最小严谨合并**：`src-tauri` 生产装配链、内嵌多源引擎字节（`src-tauri/binaries/music-dl-sidecar-x86_64-pc-windows-msvc.exe`）与运行时释放机制**保持现行已验证实现不变**；Rust 重写成果 `music-dl-sidecar-rs/` 作为完整源码与独立 crate 保留并修到本机测试全绿。

## 2. 外部提交复核发现并已修复的真实 bug
1. **Rust 编译错误（原提交在未装 Rust 工具链的环境盲写，8 处编译错误导致 crate 完全编译不过；测试目标重复编译同一批错误显示为 15 条）**：
   - `providers.rs`：`AsCap<T>` 泛型 trait 的 `impl` 签名对 `dyn Trait` 引入 `'static`/生命周期不匹配（6 处），改为 6 个直接 `Option<&dyn ...>` 实现；`ureq` v2 的 `Response::into_json` 因 `Cargo.toml` 未开 `json` feature 而不存在（1 处），已补 `features = ["json", "native-tls"]`。
   - `linkrules.rs:226`：`parse_url` 把 `&str` 赋给 `String` 字段（1 处），改为 `.to_owned()`。
   - Clippy 严格告警（`-D warnings` 下必红）：`commands.rs` 非测试构建 `CODE_GENERIC` 未使用导入；`providers.rs` 宏括号多余（6 处）；`linkrules.rs:221` 手写字符比较改 `rest.find(['/', '?', '#'])`；`cli.rs:44` 手写前缀切片改 `strip_prefix("--")`；`search_server.rs` `println!("PORT:{port}")` 与 `body.len()`；`bin/playlist_link.rs` `borrow of moved value` 与无意义 `.len() >= 1`。测试模块统一加 `#[allow(clippy::unwrap_used, clippy::expect_used)]` 以适配 crate 级 deny lint（Clippy 官方对测试断言的惯例）。
2. **4 处单测断言与 Go 真原文不符（已对照冻结 Go 源码核实，修测试而非改坏实现）**：
   - `contract` 测试把 `code: -460` 当 `code:` 前缀（Go 前缀无空格，`code: -460` 在 Go 中也归 generic/3），改为真实 `code -412` 与 `code=-460` 用例。
   - `cli` 测试断言 stderr 不含 `"cookie"`，但 Go `usage` 固定打印 `--cookie-file`，改为断言不含读 cookie 报错。
   - `songFor` 测试传入无 `id` 的 JSON 并吞掉错误，改为传含 `id` 的合法 JSON 并补测无 id 报错分支。
   - 能力表测试把 `joox` 写为 10（实际 `album` 在 joox 为 true，应为基础 6 + album + 4 扩展 = 11）。
3. **冻结基线被篡改**：外部 `fixtures/go_baseline.json` 把 `docs/BUILD.md` 和 `tests/test_sidecar_static.py` 改成了支持其空壳接线的版本。已用实验目录未改写的 21 份真原文重建 fixture 并重算全部 SHA-256 与 `concat_sha256`（`facts` 因代码文件未变而保持一致），`tests/test_go_baseline_static.py` 恢复现行原版 E9 断言（35 项）。

## 3. Go 目录归零与许可证对应源码
- 移除交付源码中的 `music-dl-sidecar/` 目录和根目录冗余 `music-dl-sidecar-embedded.exe`（与 `src-tauri/binaries/` 字节完全重复），交付包内无 `.go` / `go.mod` / `go.sum`，仅保留 1 份编译必需的 sidecar 引擎 exe。
- 上游 `music-lib` / `go-music-dl` 为 AGPL-3.0：随二进制分发的对应 Go 源码全文完整保存在 `fixtures/go_baseline.json` 的 `files` 字段（连同 `go.mod`/`go.sum`），并在 `src-tauri/licenses/CORRESPONDING_SOURCE.txt` 与 `BUILD.md` 写明导出还原方式，满足 GPL/AGPL 对应源码随附义务。

## 4. 本机实测验证
- `music-dl-sidecar-rs`：`cargo test --offline` 58 passed / 0 failed；`cargo clippy --all-targets --offline -- -D warnings` 0 告警；`cargo doc` 通过。
- 静态测试：`test_go_baseline_fixture.py`、`test_go_baseline_static.py`、`test_link_static.py`、`test_exit_code_contract.py` 及全部前端/图标/音质/播放器套件通过；`music-dl-sidecar-rs/tests/equivalence_static.py` 与 `equivalence_behavior.py` 通过。
- 主程序 `src-tauri`：离线 `cargo test --lib`、`clippy` 通过并重新构建 release `songgrab.exe`。
- 未做：真机联网音源 HTTP 烟测、GUI 开窗验收（生产路径未改动）；`music-dl-sidecar-rs` 联网内容层需填实 `endpoints.json` 后才能独立替换生产。


---

> **本代次更新**：上文的「不直接合并 InProcessRunner」是当时的阶段性判断；按用户「不做 sidecar、全部原生内嵌」的指令，当前代次已执行切换，并把 5 源能力落差、端点接线路径与超时语义如实登记于 `docs/原生内嵌切换说明.md`。冻结基线 `fixtures/go_baseline.json` 与全部等价护栏保留不变。
