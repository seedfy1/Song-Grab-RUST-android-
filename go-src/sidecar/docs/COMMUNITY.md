# 社区经验对照（本工具修法依据）

> 本文件只记录「为什么这样设计」，不做能力承诺。凡未实机验证的，统一写「信息不足」。

| 经验 / 来源 | 本工具落点 |
|---|---|
| **yt-dlp extractor 注册表**：每个 IE 声明 `IE_NAME` 与 `_VALID_URL` 正则，`YoutubeDL` 在已注册 IE 中匹配、第一个命中的接管；配 `_TESTS` 表做可复现单测（yt-dlp 官方插件开发文档、OpenDeepWiki YouTube 提取器条目） | `internal/linkrules/rules.go` 的 `Rules` = 9 个 extractor 规则，`Detect()` 统一分发；`rules_test.go` 的 `tests` 表对应 `_TESTS`，21 条纯离线用例 |
| **不自己爬页面 DOM**：yt-dlp 的经验是依赖官方内部接口而非易变的 DOM 类名，页面改版即失效（社区实践总结） | 本工具**不新增任何网页抓取**；识别只做 URL 层，内容解析交给 `music-lib` 的 `Client.ParsePlaylist`，与 sidecar `playlist-parse` 命令共用同一实现 |
| **MDN URL API / URLSearchParams**：用标准解析器分别读 hostname / path / query / fragment，不要手撕字符串做归一化 | `Candidates()` 与 `HostMatches()` 基于 Go `net/url`；`KindOf()` 只看语义片段；canonical 由上游模板构造，不改写用户原链接 |
| **上游 `go-music-dl/core/service.go` 的 `DetectSource`** 用 `strings.Contains` 判域名；同文件的 `sourceCookieHostAllowed` 用「等于或子域后缀」判 host，更安全 | 采用后一种：`HostMatches()` 要求 `host == hint` 或 `host` 以 `"."+hint` 结尾，`163.com.evil.example` 不会被误判 |
| **上游 `parseNeteaseLink` 的 candidates 思路**：网易 SPA 把 `/playlist?id=` 放 fragment 里，需把原串 / `path?query` / fragment 逐个尝试 | `Candidates()` 泛化到 7 源；咪咕 `v5/#/playlist?playlistId=` 同样受益 |
| **上游 `GetOriginalLink(source, id, type)`** 给出各源歌单链接模板；`sourceCookieHostSuffixes` 给出域名白名单 | 每条 `Rule.Canonical` 与 `HostHints` 直接对照这两处，逐源在 `Evidence` 字段写明；`kugou` 的 `gcid_` 形态上游返回空串，本工具如实留空，不自造 |
| **上游 `GetParsePlaylistFunc` / `GetPlaylistDetailFunc`** 的分派口径（B站收藏夹用 `fav:` 命名空间、`parseBiliPlaylist` 先判 `BilibiliFavoriteIDs`） | `bilibili` 规则同时收 `BV` 合集/分P、`medialist/detail/ml` 与 `favlist?fid=` 三种形态，并在 `Note` 标注 `fav:` 命名空间 |
| **`go-music-dl` README / `music-lib` README 能力矩阵**：明确列出「歌单链接解析」列，且提示「方法已接入但平台搜索接口结果不稳定；优先使用已知 ID 或链接解析」 | 这正是本工具的定位：走链接路径而非搜索路径；`docs/CAPABILITY.md` 逐源标注限制，不把「接口有」写成「数据一定有」 |
| **PlaylistAggregatorLite**（AGPL-3.0，同为 music-lib/go-music-dl 生态）：输入链接 → 统一「歌名 - 歌手」文本、多歌单聚合去重、显示各来源状态、零数据库 | `parse` 的 `--text` 输出与 `--dedup` 聚合、`DetectAll()` 保留逐条状态、不使用任何数据库/缓存服务 |
| **MusicFree 歌单导入插件**：解析出的曲目按「原曲自然平台」归属，不混喂 | `Match.Source` 明确归属；`--source` 与识别结果冲突时报错而非覆盖；Cookie 按 `cookies[source]` 取，不跨源 |
| **`internal/contract` 统一信封**（沿用本仓既有约定，退出码对齐旧 `netease-cli` 并扩展 `unsupported`） | `--json` 输出 `contract.Ok/Err`，退出码沿用 2/3/4/5/6；stderr 只做诊断，不参与业务解析 |

## 刻意没做的事

- **不跟随短链**：上游 `BilibiliShareURL` 会对 `b23.tv` 发一次 HTTP 请求展开短链。本工具 `detect` 承诺纯离线，故只把 `b23.tv` 列入 `HostHints`、不联网；要展开短链请用上游能力或显式联网步骤。属**信息不足**，未验证短链展开后的形态覆盖。
- **不把归一化链接硬塞给上游解析器**：`parse` 传 `Match.Original`（用户原链接），因为 `music-lib` 各源 `ParsePlaylist` 在自己的正则上匹配，自造的 canonical 未必被接受；yt-dlp 也是把原 URL 交给对应 IE。
- **不猜裸 id 归属**：`migu`/`joox` 的 `music-lib` 实现允许「不含 / 的裸 id」直接当歌单 ID，但裸 id 没有域名信息；本工具返回 `bare-id-ambiguous` 并要求 `--source` 显式消歧，避免同一个 `123456` 被任意指派。
- **不改 `music-dl-sidecar` 既有 24 命令契约**：新工具是同 module 下的独立 `cmd/playlist-link`，`cmd/music-dl-sidecar/commands.go` 逐字节未动。原静态断言里唯一被同步的是 `tests/test_sidecar_static.py` 的 A4 计数断言（原写死「仅 6 个 Go 文件且无 `_test.go`」，同 module 新增 4 个 `.go` 后必然假红），改为「原 6 + 工具 4」；产品代码与命令契约零改动。
