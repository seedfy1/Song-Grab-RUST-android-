# music-dl-sidecar · stdio 契约 v1

> **许可声明**：本包新增/改写部分为 MIT License（`LICENSE-UPSTREAM-MIT.txt`）；
> 上游 `go-music-dl` / `music-lib` 为 GNU AGPL-3.0（`LICENSE-UPSTREAM-AGPL-3.0.txt`）。
> 分发需同时保留两份许可文本并遵守 AGPL-3.0 义务。能力如实标注见 `docs/CAPABILITY.md`。

## 1. 调用形态

```
music-dl-sidecar <command> [flags]
```

- **command 必须是第一个参数**（标准库 `flag` 在非 flag 参数处停止解析）。
- **stdout 严格一行 JSON**（`json.Encoder` 输出，末尾换行）；成功与失败都写 stdout。
- **stderr 只写诊断/flag 报错文本，不参与业务解析**。
- 进程退出码与信封里的 `error.exit` 一致。
- 不开窗口、不启动 Web 服务、不读写任何数据库、不落盘下载文件；只做音源查询与取链。

## 2. 信封

```json
{"ok":true,"command":"search","source":"netease","data":{...},"error":null}
{"ok":false,"command":"resolve","source":"netease","data":null,
 "error":{"code":"quality_unavailable","message":"...","exit":4}}
```

| 字段 | 说明 |
|---|---|
| `ok` | 是否成功 |
| `command` | 实际执行的命令名 |
| `source` | 归一化后的音源名，无源的命令可能省略 |
| `data` | 命令结果对象，失败恒为 `null` |
| `error` | `null` 或 `{code, message, exit}` |

`message` 可能含上游错误文本；**调用方不应把 cookie 等敏感串写进 stderr/log**（本 CLI 参数里只出现 cookie 文件路径）。

## 3. 退出码与错误码

| exit | code | 含义 |
|---|---|---|
| 0 | — | 成功 |
| 2 | `usage` | 命令未知、缺参数、cookie 文件读取/解析失败、未知音源 |
| 3 | `generic` | 通用业务/网络/解析错误 |
| 4 | `quality_unavailable` | 音质不可用/不支持 |
| 5 | `restricted` | 需要登录、VIP 或版权限制 |
| 6 | `unsupported` | 该音源未实现此能力（本 CLI 新增） |

3/4/5 的关键词口径对齐旧 `netease-cli` 的 `exitCodeFor`：`quality` + `unavailable|unsupported` → 4；`-460|vip|login|copyright` → 5；其余 3。若上游错误文本不含这些关键词，会落在 3，属于文本分类的固有限制。

**机器可读事实源**：`internal/contract/exit_codes.json` 是退出码与语义的唯一声明表；`contract.go` 常量、Rust `l0/error.rs` 的 `SIDECAR_SEMANTICS`、本表及 `l4/fallback.rs` 分支均由 `tests/test_exit_code_contract.py` 在 CI 重放校验（退出码 taxonomy ADR：散文文档不可作为唯一依据；Pact 式生产方验证）。退出码只表进程状态，具体原因以信封 `error.code` 为准，消费方不应二次解码 stderr 文本。

## 4. 公共 flags

| flag | 说明 |
|---|---|
| `--source` | 音源名，见 `sources`；大小写与空白会被归一化 |
| `--keyword` | 搜索关键词 |
| `--id` | 歌曲/歌单/榜单/专辑 id |
| `--quality` | 音质档位；空为 `auto` |
| `--link` | 原始链接（parse 系列） |
| `--song` | 完整 `model.Song` JSON（来自 `search` 结果），用于需要完整元信息的 `resolve`/`lyrics` |
| `--cookie-file` | cookie JSON 文件路径，**只传路径不传值** |
| `--key` | 扫码登录会话 key |
| `--category` | 歌单分类 id |
| `--limit` / `--page` | 条数上限（0=由音源决定）/ 页码（默认 1） |
| `--available` | `qualities` 改为探测当前账号实际可用档位（联网） |
| `--version` | 等价于 `version` 命令 |

Cookie 来源（后者覆盖前者）：环境变量 `MUSIC_DL_COOKIE_<SOURCE>`（如 `MUSIC_DL_COOKIE_NETEASE`）→ `--cookie-file` 指向的 `{"netease":"...","qq":"..."}` JSON。汽水签名器沿用 music-lib 的环境变量 `QISHUI_SIGNER_URL` / `QISHUI_SIGNER_TOKEN` / `QISHUI_CLIENT_DIR`，无配置时走本机签名器。

## 5. 命令与 data

| command | 需要 | `data` 形状 |
|---|---|---|
| `sources` | — | `{sources:[{name,capabilities,quality_options}],qr_sources,protocol}` |
| `version` | — | `{version,protocol}` |
| `help` | — | `{commands}` |
| `qualities` | `--source` | `{options:[AudioQualityOption],available_only}` |
| `search` | `--source --keyword` | `{keyword,songs:[Song]}` |
| `resolve` | `--source --id` | `{source,id,quality,url,ext,bitrate}` |
| `lyrics` | `--source --id` | `{id,text}`（LRC 原文，不 trim） |
| `parse` | `--source --link` | `{song}` |
| `playlist-search` / `playlist-songs` / `playlist-parse` | `--keyword` / `--id` / `--link` | `{playlists}` / `{songs}` / `{playlist,songs}` |
| `album-search` / `album-songs` / `album-parse` | 同上 | 同上 |
| `toplists` / `toplist-songs` | `--source` / `--id` | `{toplists}` / `{songs}` |
| `categories` / `category-playlists` | `--source` / `--category` | `{categories}` / `{playlists}` |
| `recommend` | `--source` | `{playlists}` |
| `user-playlists` | `--source` | `{playlists}` |
| `hot-songs` | `--source` | `{songs}` |
| `qr-create` / `qr-check` | `--source` / `--key` | `{session}` / `{result}` |

`Song` / `Playlist` / `TopList` / `PlaylistCategory` / `AudioQualityOption` / `QRLoginSession` / `QRLoginResult` 均为 `music-lib/model` 的 JSON 原样结构（`model.Song` 字段含 `id,name,artist,album,duration,size,bitrate,source,url,ext,cover,link,extra,is_vip`），不做字段重命名。空列表输出 `[]` 而非 `null`。

### `resolve` 的字段语义（重要）

- `quality` 是**请求档位**（或 `auto`），不是最终返回档位；回退链由 `registry.DownloadURLWithQualityFallback` 执行，上游只返回 url 字符串，因此无法如实给出实际命中档位。
- `ext` / `bitrate` 是**按该源 `ListQualityOptions` 档位表查出的推导值**，不是音源服务端返回的元信息；`auto` 或未命中时留空/0。
- 取链走 `GetDownloadURLWithQuality` 的档位阶梯回退（与上游 `core.downloadURLWithQualityFallback` 等价），网易 `auto` 档沿用上游的 `netease_level` 提示、沉浸式档后置与 WeAPI 回落顺序。

## 6. 音源与能力

7 个音源（来自 `music-lib` 对应包）：`qq, netease, kugou, kuwo, migu, joox, bilibili`。

全部 9 个都实现 `Client` 的 9 个方法（search/parse/playlist/lyrics/download/quality）。扩展能力的**接口层差异**（`sources` 的 `capabilities` 即按此类型断言生成）：

| 能力 | 缺失的音源 |
|---|---|
| album | `bilibili` |
| recommend | `migu`, `joox`, `bilibili` |
| user-playlists | 无 |
| toplist / hot-songs / category | 无缺失 |

调用缺失能力时返回 `unsupported` / exit 6。`capabilities` 是**接口能力位**：music-lib 某些源对可选能力提供 stub 实现，有接口不等于能返回真实数据，实际结果以命令返回为准。

扫码登录源（5 个）：`netease, qq, qq_wx, kugou, bilibili`；`qq_wx` 走 qq 包的微信分支。

## 7. 例外：`search-server`（常驻本地 HTTP sidecar）

这是从用户提供的 `music-dl.exe`（console 版，cobra CLI）里拆出的**隐藏命令 `search-server`**，契约与上游 `go-music-dl/cmd/music-dl/search_server.go` 逐字段一致。它不遵守第 1–2 节的「一行 JSON 信封」规则：

```
music-dl-sidecar search-server [--cookie-file ...]
→ stdout 第一行：PORT:<随机端口>\n   （随后不再写业务输出）
→ 父进程 GET http://127.0.0.1:<port>/search?keyword=<词>&sources=<逗号分隔音源>
```

| 项 | 行为 |
|---|---|
| 监听 | `127.0.0.1:0`（仅本机、随机空闲端口） |
| 方法 | 仅 GET；非 GET → 405 `method not allowed` |
| 参数 | 缺 `keyword` → 400 `missing keyword`；缺 `sources` → 400 `missing sources` |
| 多源 | 按 `sources` 逗号拆分并发查询；未知源与单源错误**静默跳过**（与上游一致） |
| 排序 | 先按 `source` 升序，再按 `name` 升序 |
| 响应头 | `Access-Control-Allow-Origin: *`，`Content-Type: application/json; charset=utf-8` |
| 响应体 | `{"keyword":...,"sources":[...],"songs":[...],"total":N}` |
| song 字段 | 仅 `id,name,artist,album,duration,source,cover`（7 个，不透传 `Extra`/`URL`） |
| 超时 | `ReadTimeout 30s` / `WriteTimeout 60s` |

`search-server` 是常驻进程：正常终止由父进程关闭，错误写 stderr 并返回 exit 3。cookie 仍走 `--cookie-file` / `MUSIC_DL_COOKIE_<SOURCE>`，等价于上游 `core.LoadSourceCookies()` 但不依赖 gorm/sqlite 配置库；音源查找等价于上游 `core.GetSearchFunc`（本包 `lookupFor`）。

**能力边界**：这个模式只提供多源 `search`，不提供取链/歌词/歌单等能力；需要那些能力请用第 5 节的信封命令。

## 8. 与旧 netease-cli 的关系

| 项 | 旧 netease-cli | 本 CLI |
|---|---|---|
| 音源 | 仅网易 | 7 源 |
| 命令 | `search` / `resolve` / `lyrics` | 23 个 stdio 命令（另有 1 个 `search-server` 常驻 HTTP 例外，合计 24，见第 7 节） |
| stdout | 裸 JSON 数组/对象 | 统一信封 |
| 错误 | stderr 文本 + 退出码 | stdout JSON `error` + 退出码（2/3/4/5 语义对齐） |
| cookie | `--cookie-file` 指向单源文本 | `--cookie-file` 指向多源 JSON + 环境变量 |

**源码包本身不含 Rust 接线；本体包以内嵌方式接线**：`l1/embedded_sidecar.rs` 的编译期字节 + 运行时释放、Rust 侧适配层（`l1/music_dl_sidecar.rs`）与命令注册由本体包 `肥鱼音乐_多源完整版` 提供，不再有 `externalBin` 声明；信封解析约定见本文件第 1–6 节。本段只描述 sidecar 源码包的边界，不代表本体包未接线。
