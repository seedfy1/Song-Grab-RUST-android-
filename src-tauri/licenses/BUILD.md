# 构建与来源说明

## 1. 来源

| 项 | 值 |
|---|---|
| 上游项目 | `github.com/guohuiyuan/go-music-dl`（main 分支，**AGPL-3.0**），本包只抽取其音源注册层与音质阶梯逻辑 |
| 音源库 | `github.com/guohuiyuan/music-lib v1.1.3-0.20261223113343-cd52402dbd15`（与上游 `go.mod`/`go.sum` 同版本） |
| 用户提供的二进制包 | `/data/inputs/music-dl-desktop-go.zip` 内 `music-dl-desktop-go.exe`（PE32+ GUI，34 MB）；`/data/inputs/music-dl.zip` 内 `music-dl.exe`（PE32+ **console**，35 MB，cobra CLI，含隐藏 `search-server`）。两者均无源码，仅用于确认上游生态与契约，不作为本包输入 |
| 拆分口径 | sidecar CLI 源码已按 Go 基线冻结规则完整存于包根 `fixtures/go_baseline.json`（`files` 字段逐字全文，可原样导出还原整个目录）；本体包当前已改用 `music-dl-sidecar-rs` 的 Rust 进程内实现，不再随包分发 Go 编译二进制；本 CLI 的 Go 对应源码仍由 `fixtures/go_baseline.json` 完整提供（见下） |

上游文件对应关系：

| 本包文件 | 抽自上游 |
|---|---|
| `internal/registry/registry.go` | `core/sources.go`（音源表、`defineSource` 泛型、`sourceClient`）、`core/soda_client.go`（汽水签名器配置） |
| `internal/registry/quality.go` | `core/audio_quality.go`（`audioQualityFallbackOrder` / `downloadURLWithQualityFallback` / 沉浸式档位规则） |
| `internal/contract/contract.go` | 新写；退出码口径对齐 `go-music-dl` 与旧 `netease-cli` 的 `exitCodeFor` |
| 冻结基线内 `cmd/music-dl-sidecar/search_server.go` | `cmd/music-dl/search_server.go`（隐藏 `search-server` 常驻本地 HTTP sidecar，`PORT:%d` + `/search`） |
| 冻结基线内 `cmd/music-dl-sidecar/*.go` | 新写；命令分发与 stdio 契约 |

去掉的依赖：`gorm`/`sqlite`、`gin`/web 模板与静态资源、`gioui`/webview 桌面层、`bubbletea` TUI、播放器与下载队列、`CookieManager`（配置库）。`go.mod` 只剩 `music-lib` 与其间接依赖 `golang.org/x/text v0.39.0`。

## 2. 构建

需要 Go ≥ 1.25.1（上游 `go.mod` 声明 `go 1.25.1`，music-lib 声明 `go 1.25.0`）：

```bash
# 前置：Go 侧 21 个源文件已冻结在 fixtures/go_baseline.json，需先导出还原目录
python3 -c "import json;d=json.load(open('../fixtures/go_baseline.json',encoding='utf-8'));import os,pathlib;[ (pathlib.Path(p).parent.mkdir(parents=True,exist_ok=True),pathlib.Path(p).write_text(t,encoding='utf-8')) for p,t in d['files'].items() ]"
cd music-dl-sidecar
go mod tidy          # 会按 go.sum 校验并补全（离线需提前备好 module cache）
go vet ./...
go build -o music-dl-sidecar.exe ./cmd/music-dl-sidecar
```

产物为单个 console 子系统的 exe；本体包当前不再内嵌该二进制；生产装配走 Rust 进程内 crate，也不经 `externalBin` 分发。

## 3. 本地冒烟（开放网络）

```bash
./music-dl-sidecar sources
./music-dl-sidecar search-server   # 常驻：stdout 输出 PORT:<port>
./music-dl-sidecar help
./music-dl-sidecar qualities --source netease
./music-dl-sidecar search --source netease --keyword 晴天 --limit 3
./music-dl-sidecar resolve --source netease --id 3416268491 --quality exhigh
./music-dl-sidecar lyrics --source netease --id 3416268491
./music-dl-sidecar album-search --source qq --keyword 周杰伦
./music-dl-sidecar qr-create --source netease
```

每条应输出一行 JSON；失败时检查 `error.code`/`error.exit` 与进程退出码是否一致。cookie 需要时：

```bash
# 只传路径，不把 cookie 值放进命令行
./music-dl-sidecar search --source netease --keyword 晴天 --cookie-file ./cookies.json
```

## 4. 本环境已验证 / 未验证

**已验证**：Go 源文件经 tree-sitter Go 语法解析无 ERROR 节点；`tests/test_sidecar_static.py` 静态断言全通过（含 `search-server` 契约一致性）；`go.mod`/`go.sum` 版本与上游逐行一致；7 个音源码的 `Client` 方法集与扩展能力差异、5 组 QR 函数符号已对照 music-lib 源码核对；契约与命令分支逐条对照。

**未验证（信息不足）**：本包为源码交付，未编译；`music-dl.exe` 的 `search-server` 未实机运行（Windows PE + 沙盒白名单拦截音源域名），契约依据为上游源码与 exe 内字符串交叉印证；沙盒无 Go 工具链，`go build` / `go vet` / `go test` 未跑；泛型实例化、接口断言、依赖图求解无法在此确认；网易等端点被沙盒出口白名单以 `403 policy_default_denied` 拒绝，联网可用性需在本地开放网络验证；`--available` / `resolve` / 扫码登录等联网命令的实机结果未验证；music-lib 各源 stub 实现的真实数据返回情况未知。

## 5. 许可声明（MIT 与 AGPL-3.0 并存，勿混淆）

- **本包新增/改写部分**（命令分发、统一信封、注册表与质量逻辑的拆分与薄封装）声明 **MIT License**，全文见包根 `LICENSE-UPSTREAM-MIT.txt`；Copyright (c) 2026 SongGrab integration contributors。
- **上游 `go-music-dl` 与 `music-lib` 的 LICENSE 文件为 GNU AGPL-3.0**（非 MIT），全文见包根 `LICENSE-UPSTREAM-AGPL-3.0.txt`。早期文档把上游写成 MIT 属误判，此处更正。
- 分发时请同时保留两份许可文本，并遵守 AGPL-3.0 对上游代码及其衍生部分的义务；本包未复制业务界面或静态资源。
- 能力边界（哪些音源「接口有、数据空壳」）见包根 `docs/CAPABILITY.md`。
