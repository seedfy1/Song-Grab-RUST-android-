# 7 源歌单链接解析工具（融合版说明）

> 本文件已融入 `肥鱼音乐_多源完整版_20261225.zip`；命令均以本包根目录为当前目录。

一个独立 CLI：把 7 个音源的歌单分享链接 **识别 → 归一化 → 解析成统一曲目文本/JSON**。
与 `music-dl-sidecar` 同一个 Go module，复用其 `internal/registry` 客户端与 `internal/contract` 信封；**不改动 sidecar 既有 24 命令契约**。

## 7 个源

`bilibili` `netease` `qq` `kugou` `kuwo` `migu` `joox`（与当前 7 源口径一致；`qq_wx` 是扫码分支不计入，已移除的 soda/apple/spotify/jamendo/qianqian/fivesing 不在内）。

## 构建

```bash
cd music-dl-sidecar
go build -o playlist-link.exe ./cmd/playlist-link
go test ./internal/linkrules          # 18 条纯离线 golden 用例
```

零新增依赖：`go.mod` 只保留 `music-lib v1.1.3-0.20261223113343-cd52402dbd15` 与间接 `x/text`，与原包逐行一致。

## 用法

```bash
# 列出 7 源规则、证据与能力限制（纯离线）
playlist-link sources
playlist-link sources --json

# 只识别，不发任何网络请求
playlist-link detect 'https://music.163.com/#/playlist?id=123456'
playlist-link detect --json '分享：https://www.bilibili.com/medialist/detail/ml123456 收好'

# 识别并拉歌单内容（需网络）
playlist-link parse 'https://y.qq.com/n/ryqq/playlist/7788'
playlist-link parse --dedup '链接1' '链接2'      # 多歌单聚合去重，统一「歌名 - 歌手」文本
playlist-link parse --json '链接'                 # 统一信封 {ok,command,data:{results:[]}}
playlist-link parse --cookie-file ./cookies.json '链接'

# 裸 id 无域名信息，必须显式指定源（migu/joox 接受裸 id）
playlist-link parse --source migu '123456'
```

Cookie 只走 `--cookie-file` 指向的 `{"netease":"...","qq":"..."}` JSON 或 `MUSIC_DL_COOKIE_<SOURCE>` 环境变量（后者覆盖前者），参数里不出现明文值。退出码沿用 sidecar 的 `2` usage / `3` generic / `4` quality / `5` restricted / `6` unsupported；`--json` 的逐条状态在 `results` 里，不伪造整体成功。

## 设计要点

- 借鉴 yt-dlp 的 extractor 注册表与 `_TESTS` 表：7 条 `_VALID_URL` 式规则 + 统一分发，规则逐条写明取证来源（`music-lib` 各源 `ParsePlaylist` 正则、上游 `GetOriginalLink` / `DetectSource` / `sourceCookieHostSuffixes`）。
- 借鉴 MDN URL API 用 `net/url` 解析而非手撕字符串；SPA fragment 按上游 `parseNeteaseLink` 的 candidates 思路处理。
- 域名判定用「等于或子域后缀」（上游 `sourceCookieHostAllowed` 口径），`163.com.evil.example` 不会被误收；未知域名直接拒绝。
- **传原链接给 `ParsePlaylist`，不传自造 canonical**：上游各源在自己的正则上匹配，硬塞归一化 URL 可能不被接受。
- 裸 id 不猜源，返回 `bare-id-ambiguous` 并要求 `--source`；`--source` 与识别结果冲突时报错而非覆盖。
- 借鉴 PlaylistAggregatorLite：`--text` 统一「歌名 - 歌手」、多链接聚合去重、逐条状态，零数据库。

## 文件

| 路径 | 作用 |
|---|---|
| `internal/linkrules/rules.go` | 7 源规则表（唯一事实源）、域名提示、candidates、kind 判定 |
| `internal/linkrules/detect.go` | `Detect` / `DetectAll` / 裸 id 消歧 |
| `internal/linkrules/rules_test.go` | `_TESTS` 风格 18 条离线用例 |
| `cmd/playlist-link/main.go` | `sources` / `detect` / `parse` 三个子命令 |
| `fixtures/go_baseline.json` → `docs/COMMUNITY.md` | 社区经验对照与刻意没做的事 |
| `fixtures/go_baseline.json` → `docs/CAPABILITY.md` | 7 源能力如实标注、接线建议 |
| `tests/test_link_static.py` | 静态断言（无需 Go 工具链可跑） |

其余文件（`go.mod`、`go.sum`、`internal/registry/*`、`internal/contract/*`、`cmd/music-dl-sidecar/*`、`docs/CONTRACT.md`、`docs/BUILD.md`、`README.md` 等）与现有 `music-dl-sidecar` 源码包**逐字节一致**（冻结于 `fixtures/go_baseline.json`，SHA-256 已校验）。唯一的既有文件改动是 `tests/test_sidecar_static.py` 的 A4 断言：原写死「仅 6 个 Go 源文件且无 `_test.go`」，同 module 新增 4 个 `.go` 后必然假红，故同步为「原 6 + 工具 4，`_test.go` 仅规则表」——**只动这一条计数断言，不改任何产品代码与 24 命令契约**。

## 如实标注

- 沙盒无 Go 工具链：**未编译、未跑 `go test` / `go vet`**；`rules_test.go` 请以本地 `go test ./internal/linkrules` 为准。
- 音源域名仍被出口白名单以 `403 policy_default_denied` 拒绝：**未联网烟测**，7 源实际曲目数、VIP/登录态、线上可用性全部属信息不足。
- `detect` 承诺纯离线，因此**不展开 `b23.tv` 短链**；展开后的形态覆盖属信息不足。
- 本工具未接入 SongGrab 主程序（`generate_handler!` / `capabilities` 未改），接线建议见 `fixtures/go_baseline.json` 内 `docs/CAPABILITY.md` 第 4 节。
- 许可：上游 `go-music-dl` / `music-lib` 为 **AGPL-3.0**，本包新增/改写部分声明 MIT；分发时两份许可文本同时携带（见包内 `docs/BUILD.md` 第 5 节）。
