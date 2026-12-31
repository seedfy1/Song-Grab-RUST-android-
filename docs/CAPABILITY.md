# 7 个音源能力如实标注

> **本代次形态（原生内嵌）**：Go 编译 PE 子进程已由 `music-dl-sidecar-rs` 的 Rust 进程内实现取代，包内无任何 exe 与 `include_bytes!`。下文关于 `music-lib` / stub 的描述仍是**上游能力口径**，但当前进程内形态下 `endpoints.json` 28 项全空，5 个 sidecar 源联网返回 `generic/3`；「列得出名字 ≠ 真能搜到」依然成立，且落差比子进程形态更明确。接线依据见 `docs/音源端点接线依据.md`，切换说明见 `docs/原生内嵌切换说明.md`。

> 结论先行：**「列得出名字」≠「真能搜到」**。本包只保证 7 个音源的键、显示名、开关、Cookie/扫码入口与路由装配齐全；除 B站 / 网易有本仓可查的纯 Rust 实现外，其余 5 源的能力来自 `music-lib`，其中不少可选能力是**接口有、数据是空壳**（返回 `ErrXxxUnsupported` 或固定错误）。

## 1. 装配与证据等级

| 音源键 | 显示名 | 装配方式 | 我们能确证到哪一步 |
|---|---|---|---|
| `bilibili` | B站 | 本仓纯 Rust 内置（`l1/bili.rs` / `bili_link.rs` / `bili_search.rs`） | 源码可查，含搜索、取链、扫码登录 |
| `netease` | 网易 | 本仓纯 Rust 内置（`l1/netease_search.rs` / `netease_resolve.rs` / **新增 `netease_lyrics.rs`**） | 源码可查，含搜索、档位阶梯取链、在线 LRC 歌词 |
| 其余 5 源 | 见下表 | `music-dl-sidecar` → `music-lib` 对应包 | 已核对方法集与 stub 源码；**端点线上可用性未验证** |

5 个 sidecar 搜索源：`qq, kugou, kuwo, migu, joox`。
`qq_wx` 只是 `qq` 包的微信扫码分支（`CreateWXQRLogin` / `CheckWXQRLogin`），**不是独立搜索音源**，因此不计入 7 源。

## 2. `Client` 接口与空壳证据

冻结基线 `fixtures/go_baseline.json` 内 `internal/registry/registry.go` 的 `Client` 要求 9 个方法：`Search, SearchPlaylist, GetPlaylistSongs, GetDownloadURL, GetLyrics, Parse, ParsePlaylist, AvailableQualityOptions, GetDownloadURLWithQuality`。**7 个音源码全部实现这 9 个方法**——这是「接口有」的确证，但**不等于这些方法都返回真实数据**。

逐个音源核对 `music-lib@v1.1.3-0.20261223113343-cd52402dbd15` 源码后，确证为空壳的能力（`return nil, model.ErrXxxUnsupported` 或固定错误）：

| 音源 | 确证为空壳的能力 | 源码证据 |
|---|---|---|
| `qq` | 无（`Search` 转发 `searchMusicuSongs`，`SearchAlbum` 转发真实实现） | `qq/qq.go` / `qq/quality.go` |
| `kugou` | 无确证空壳 | `kugou/*.go` |
| `kuwo` | `GetUserPlaylists` | `return nil, model.ErrUserPlaylistsUnsupported` |
| `migu` | `GetUserPlaylists`；`GetRecommendedPlaylists` 无接口 | 同上 |
| `joox` | `GetTopLists` / `GetTopListSongs` / `GetHotSongs` / `GetUserPlaylists` | 同上 |
| `bilibili`（music-lib 侧） | `GetPlaylistCategories` / `GetCategoryPlaylists` / `GetTopLists` / `GetTopListSongs` / `GetHotSongs` / `GetUserPlaylists` | 同上；B站音源在本仓走纯 Rust 实现，不用这些 stub |

接口层的能力差异（按 `sources` 命令的 `capabilities` 生成口径）：

| 能力 | 缺失该接口的音源 |
|---|---|
| album（`provider.AlbumProvider`） | `bilibili` |
| recommend（`provider.RecommendedPlaylistProvider`） | `migu`, `joox`, `bilibili` |
| user-playlists | 无 |
| toplist / hot-songs / category | 接口齐，但上表大量为 stub |

调用缺失接口 → `unsupported` / exit 6；调用 stub → 空列表或 `ErrXxxUnsupported`（经 `Classify` 落 exit 3）。**两者都不算「搜到了」**。

## 3. 界面与后端如何避免误认

- `l0/source_catalog.rs` 的 `Capability::Builtin` / `Capability::SidecarStubRisk` 是唯一事实源；前端 `source_catalog` 命令返回 `stub_risk`，音源开关对 5 个源标注「（接口有）」。
- 候选来源标签按 `source.platform` 泛化渲染（`sg-src-extra`），不把未知源硬说成 B站或网易。
- 「浏览器试听」只按 `BILI_PREVIEW_URL_RE` 判定 `canonical_url`；非 B站候选右键给出 disabled 提示「仅 B站 BV 链接可在浏览器试听」，不假装其他源能试听。
- `trial_multi_with` 里单源失败只记 note，未经 L3 判据的首项一律 `pending`，不把「接口返回了某个名字」当「已选中」。
- `wired_port_count()` = 6 个 L2 基础端口 + 已装配音源数（默认 7），注释明确「不等于 7 源都能搜到数据」。

## 4. 信息不足（不瞎编）

- 沙盒出口白名单以 `403 policy_default_denied` 拒绝网易等音源域名，**任何音源的真实搜索/取链结果都未在本环境验证**。
- 本沙盒无 Go / Rust 工具链，`go build` / `cargo check` / `cargo test` / NSIS 打包均未复核；用户侧已产出 `music-dl-sidecar.exe`（Go 1.27.5）与 `songgrab.exe`（已含音乐功能层命令串），编译期类型与宏展开对沙盒属信息不足。
- 各源是否需要 Cookie、Cookie 是否生效、扫码登录 5 源的实机状态流转，均需本地开放网络验证。
- 本表基于 `music-lib` 固定版本源码的静态核对；上游更新后需重新核对，不自动继承。

### 4.1 外部联网烟测回执（用户本地提供，非本环境验证）

> 口径说明：这是**早期 13 源版本**的实机回执；当前包为 7 源口径，`soda` / `apple` / `spotify` / `jamendo` / `qianqian` / `fivesing` 已不在装配内，下表对应行只作历史记录，**不作为当前 7 源的能力证据**。关键词「晴天」，每源最多 2 首。

| 结果 | 音源 |
|---|---|
| 各返回 2 首，正常 | 网易云、QQ、酷我、咪咕、千千、Apple、5sing、JOOX、B站 |
| 请求成功但 0 首 | 酷狗 |
| 明确报错 | 汽水音乐（空响应）、Jamendo（HTTP 500） |
| 20 秒超时 | Spotify |

网易云单独验证：`standard` 档返回 mp3 / 128 kbps，`m801.music.126.net` 真实链接；`lyrics --source netease --id 3416268491` 返回 `[00:05.00]纯音乐，请欣赏`。这也印证「早期内置版歌词返回无」是 Rust 未接歌词接口，不是网易没数据。上表未做本环境复核，实机状态可能变化。

## 5. 许可

上游 `go-music-dl` 与 `music-lib` 的 `LICENSE` 文件为 **GNU AGPL-3.0**（见包内 `LICENSE-UPSTREAM-AGPL-3.0.txt`）；本整合包新增/改写部分声明 MIT（`LICENSE-UPSTREAM-MIT.txt`）。`fixtures/go_baseline.json` 内 `docs/BUILD.md` 与 `docs/CONTRACT.md` 均保留许可声明段。分发时请同时携带两份许可文本并遵守 AGPL-3.0 对上游衍生部分的义务。
