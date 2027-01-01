# music-dl-sidecar

从 `go-music-dl` 拆出的**音源 sidecar CLI 源码**：把上游 `core` 里的音源注册表与音质阶梯逻辑独立出来，去掉 Web/TUI/数据库/播放器，只留 `music-lib` 音源库，用 stdio JSON 对外提供能力。

- 7 个音源：`qq, netease, kugou, kuwo, migu, joox, bilibili`
- 24 个命令（23 个 stdio 信封命令 + 1 个常驻 `search-server`）：搜索、取链、歌词、解析、歌单/专辑、榜单、分类、推荐、用户歌单、热门单曲、扫码登录、音质档位、能力枚举
- 统一信封 + 退出码（2/3/4/5 对齐旧 `netease-cli`，新增 6=能力不支持）
- cookie 只走文件路径或环境变量，参数里不出现明文值
- **不改动 songgrab，不做 externalBin 接线**

```bash
go build -o music-dl-sidecar.exe ./cmd/music-dl-sidecar
./music-dl-sidecar sources
./music-dl-sidecar search-server   # 常驻：stdout 打印 PORT:<port>
./music-dl-sidecar search --source netease --keyword 晴天 --limit 3
```

详见：

- `docs/CONTRACT.md` — 完整 stdio 契约、命令、字段语义、能力差异
- `docs/BUILD.md` — 来源对应、构建步骤、已验证/未验证边界
- `tests/test_sidecar_static.py` — 包内静态断言（可 `python3 tests/test_sidecar_static.py` 直接跑）

目录：

```
go.mod / go.sum
cmd/music-dl-sidecar/main.go       # flag、cookie、分发、退出码、stdout 信封
cmd/music-dl-sidecar/commands.go   # 23 个信封命令实现
cmd/music-dl-sidecar/search_server.go # 拆自上游的常驻本地 HTTP sidecar
internal/registry/registry.go      # 音源注册表（拆自 core/sources.go）
internal/registry/quality.go       # 音质阶梯回退（拆自 core/audio_quality.go）
internal/contract/contract.go      # 信封与错误码
docs/  tests/
```

> 本包为源码交付，沙盒无 Go 工具链，未编译、未实机联网验证。
