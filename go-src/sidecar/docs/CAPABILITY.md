# 7 源歌单链接解析能力如实标注

> 结论先行：**7 源都配了识别规则 ≠ 7 源都能拉到歌单内容**。本文件区分「URL 层识别（本工具，纯离线、可验证）」与「内容层解析（music-lib + 线上接口，未在本环境验证）」。
> 事实源：`internal/linkrules/rules.go` 的 `Rules`、上游 `core/service.go` 的 `DetectSource` / `GetOriginalLink` / `sourceCookieHostSuffixes`、`music-lib` 各源 `playlist.go` 的 `ParsePlaylist`、`go-music-dl` 与 `music-lib` README 能力矩阵。

## 1. 7 源规则表

| 源 | 显示名 | 域名提示 | 歌单链接形态（取自 music-lib ParsePlaylist 正则 / 上游 GetOriginalLink） | 裸 id |
|---|---|---|---|---|
| `bilibili` | B站 | bilibili.com, b23.tv | `BV…`（合集/分P）、`medialist/detail/ml<数字>`、`favlist?fid=<数字>` | 否 |
| `netease` | 网易云 | 163.com, 126.net | `#/playlist?id=<数字>`（fragment SPA）、`/playlist/<数字>` | 否 |
| `qq` | QQ音乐 | qq.com, gtimg.cn, qpic.cn | `/n/ryqq/playlist/<纯数字>`、`playlist?id|disstid|dissid=<纯数字>` | 否 |
| `kugou` | 酷狗 | kugou.com, kugou.net, kgimg.com | `/yy/special/single/<数字>.html`、`/songlist/gcid_<字母数字>` | 否 |
| `kuwo` | 酷我 | kuwo.cn, kuwo.com, kwcdn.com | `playlist_detail/<数字>` | 否 |
| `migu` | 咪咕 | migu.cn, migumusic.com, 12530.com | `playlistId=<数字>`、`musicListId=<数字>`、`(playlist|songlist)/<数字>` | 是 |
| `joox` | JOOX | joox.com, jooxcdn.com | `joox.com/<地区>/playlist/<id>`、`playlistid|playlist_id|id=` | 是（len>8） |

`qq_wx` 只是 `qq` 的微信扫码分支，不是独立音源，不在 7 源内。已移除的 `soda` / `apple` / `spotify` / `jamendo` / `qianqian` / `fivesing` 不在表内。

## 2. 内容层限制（来自上游 README 与源码，逐源不夸大）

| 源 | 上游标注的限制 |
|---|---|
| `kugou` | 普通歌单未登录受官方限制可能只出前 10 首；`gcid_` 形态上游 `GetOriginalLink` 返回空串，本工具 canonical 如实留空 |
| `bilibili` | 专辑能力为空；歌单链接解析可用，收藏夹走上游 `fav:` 命名空间，短链 `b23.tv` 需重定向展开（本工具不联网） |
| `joox` | 歌单支持 OpenJOOX 接口与网页数据兜底，结果依赖线上可用性 |
| `migu` | 歌单歌曲使用 MIGUM3 接口 |
| `netease` / `qq` / `kuwo` | 上游矩阵中歌单链接解析列为可用；实际曲目数/VIP/登录态随账号与线上接口变化 |

**共性**：7 个源在 `registry.Client` 接口上都有 `ParsePlaylist`（这是「接口有」），但接口存在不等于每次都返回真实数据；上游 README 的 ⚠️ 标注即指「方法已接入但平台搜索接口结果不稳定，优先使用已知 ID 或链接解析」。

## 3. 本工具确证到哪一步

| 层 | 状态 |
|---|---|
| URL 识别 / ID 抽取 / 音源归属 / canonical 构造 | ✅ 纯离线，`internal/linkrules/rules_test.go` 18 条 golden 用例可复跑 |
| 分享文案里抽链接、fragment SPA 归一化、域名后缀白名单、裸 id 不猜源 | ✅ 同上 |
| 与 `registry.For(...).ParsePlaylist(...)` 的接线 | ✅ 源码可查，走与 sidecar `playlist-parse` 相同的客户端 |
| 统一信封、退出码、Cookie 只走路径/环境变量 | ✅ 沿用 `internal/contract` |
| 实际拉到歌单内容、曲目数、各源线上可用性 | ❌ **信息不足**：本沙盒无 Go 工具链，且音源域名被出口白名单以 `403 policy_default_denied` 拒绝，未联网烟测 |
| 编译期类型检查 / `go vet` / `go test` | ❌ **信息不足**：沙盒无 Go 工具链；`rules_test.go` 需本地 `go test ./internal/linkrules` 验证 |
| 短链 `b23.tv` 展开后的形态覆盖 | ❌ **信息不足**：本工具刻意不联网，见 `docs/COMMUNITY.md` |

## 4. 与主程序的接线建议（未实施）

本工具是独立 CLI，不改动 `music-dl-sidecar` 的 24 命令契约，也不改 SongGrab Rust 源码。若要接进桌面端，最小路径是：

1. 在 `src-tauri/src/l5/` 新增一条 `playlist_link_detect` / `playlist_link_parse` 命令，参数只带链接文本与可选 `--source` 等价字段；
2. 命令内经 `tauri-plugin-shell` 或既有 `CommandRunner` 调 `playlist-link detect --json` / `parse --json`（统一信封可直接 serde 反序列化）；
3. 前端把解析结果接到既有「导入歌单」/「播放队列」链路。

**当前未做**：这一步涉及 SongGrab 主程序改动与命令注册，超出「做工具」范围；`generate_handler!` 与 `capabilities` 均保持现状。
