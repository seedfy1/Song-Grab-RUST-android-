# 音乐功能命令契约（Rust 后端 + WebView 播放器已接线）

> 全部命令经 Tauri `invoke(command, args)` 调用。音乐功能层现有 **45 条**命令（原 35 条 + 整套重做新增 10 条），全仓 `generate_handler!` 共 **96 条**；独立播放器 `src/player.js` 在 WebView 侧用真实的 `<audio id="plAudio">` 输出声音。
> 下载界面与听歌界面是两个独立视图：听歌视图由设置里的「跳转到播放器」进入，播放器顶栏可返回下载；两者共用原有四档界面材质。`main.js` 保留原有下载逻辑并补充两模式结果封面缩略图、纯图形直接播放按钮与代理装配态查询，新增的 `/player.js` 负责听歌视图、音乐层接线与真实 `<audio>` 输出。
> 变更类命令返回统一 `CommandOutcome { ok, status, command, message }`；查询类返回下表 DTO；
> 失败返回 `Err(String)`（L0 `AppError` 的脱敏文本），不伪造成功。
> 命令清单与 `lib.rs::generate_handler!` 双向一致（96 条）。原音乐层 35 条见 A–E，新增 10 条见 F。

## A. 在线播放会话（16）

| 命令 | 入参 | 返回 | 语义 |
|---|---|---|---|
| `player_state` | — | `PlayerSnapshot` | 状态 + MPRIS Metadata + MediaMetadata + positionState |
| `player_set_queue` | `tracks: TrackRef[]`, `start?` | `CommandOutcome` | 装载队列；空队列清继续顺序并置 Stopped。`start` 越界（≥ 队列长度）时回落到下标 0，不报错 |
| `player_play` | — | `CommandOutcome` | 后端状态置 `Playing`；`player.js` 先调用 `audio.play()`，成功后同步后端 |
| `player_pause` | — | `CommandOutcome` | 前端暂停 `audio`，后端状态置 `Paused` |
| `player_stop` | — | `CommandOutcome` | 前端暂停 `audio`；后端状态置 `Stopped` + 位置归零（保留队列） |
| `player_next` | — | `CommandOutcome` | Track 循环原地重播；Playlist 回绕；到末尾且无循环返回 Failed；洗牌开启时按确定性轮转循环 |
| `player_prev` | — | `CommandOutcome` | 先回播放历史，再线性回退 |
| `player_seek` | `positionUs: i64` | `CommandOutcome` | MPRIS `Seeked` 语义，负值钳到 0；前端随后写 `audio.currentTime` |
| `player_set_volume` | `volume: f64` | `CommandOutcome` | 后端钳制到 0.0–1.0；前端同步 `audio.volume` / `audio.muted` |
| `player_set_rate` | `rate: f64` | `CommandOutcome` | 后端 0/非有限值归一到 1.0；前端同时写 `audio.playbackRate`，实际音高变化由 WebView 决定 |
| `player_set_repeat` | `mode: "none"/"track"/"playlist"` | `CommandOutcome` | 其它值 `Err`；前端负责曲终重播/下一首 |
| `player_set_shuffle` | `enabled: bool` | `CommandOutcome` | 确定性顺序轮转，非随机洗牌；后端决定下一首下标，前端加载该曲 |
| `player_resolve` | `id: string`, `quality?` | `ResolvedLinkDto` | 经 L4 九源路由取链，不新增网络栈 |
| `player_lyrics` | `id: string` | `LyricsOutcome` | 同一路由的 lyrics；无歌词时 `hasLyrics=false`，不伪造内容 |
| `player_media_session` | — | `MediaSessionDto` | 后端 `playbackState` / `metadata` / `positionState`；前端另尝试写浏览器 `navigator.mediaSession` |
| `player_mpris` | — | `MprisDto` | 仅属性与能力位的数据视图，供界面查看；**未接 D-Bus，不是系统媒体控件** |

## B. 收藏（4，对标 OpenSubsonic getStarred；整套重做后按收藏夹组织）

| 命令 | 入参 | 返回 |
|---|---|---|
| `favorite_add` | `track: TrackRef` | `CommandOutcome`（进**默认收藏夹**，同 id 覆盖时间戳） |
| `favorite_remove` | `id` | `CommandOutcome`（从**所有**收藏夹移出，红心回空心） |
| `favorite_list` | — | `Favorite[]`（含 `starred_at`；跨夹展平去重） |
| `favorite_has` | `id` | `bool`（是否属于至少一个收藏夹） |

## C. 歌单（8，对标 MPD stored playlist；整套重做后支持自定义封面）

| 命令 | 入参 | 返回 |
|---|---|---|
| `playlist_create` | `name` | `Playlist` |
| `playlist_rename` | `id`, `name` | `CommandOutcome` |
| `playlist_delete` | `id` | `CommandOutcome` |
| `playlist_add_track` | `id`, `track` | `CommandOutcome`（同 id 不重复） |
| `playlist_remove_track` | `id`, `trackId` | `CommandOutcome` |
| `playlist_list` | — | `Playlist[]`（含 `cover`，为空表示无封面） |
| `playlist_detail` | `id` | `Playlist?` |
| `playlist_to_queue` | `id`, `start?` | `CommandOutcome`（对标 SMTC MediaPlaybackList 交接） |

## D. 交换格式（4）

| 命令 | 入参 | 返回 | 格式 |
|---|---|---|---|
| `playlist_export_xspf` | `id` | `PlaylistText` | XSPF v1，`application/xspf+xml`，duration 毫秒 |
| `playlist_export_m3u8` | `id` | `PlaylistText` | `#EXTM3U` + `#EXTINF`，UTF-8 |
| `playlist_import_xspf` | `name`, `text` | `Playlist` | 仅扁平 `<track>` 子集 |
| `playlist_import_m3u8` | `name`, `text` | `Playlist` | 仅 `#EXTINF` + 资源行 |

## E. 库状态（2）

| 命令 | 返回 |
|---|---|
| `library_stats` | `LibraryStats { favorites, folders, playlists, tracks, path }` |
| `library_ready` | `CommandOutcome`（只报告装配路径，不写业务数据） |

## F. 多收藏夹与封面（10，整套重做新增）

| 命令 | 入参 | 返回 | 语义 |
|---|---|---|---|
| `collection_folder_list` | — | `FavoriteFolder[]` | 含 `id/name/cover/isDefault/createdAt/updatedAt/tracks` |
| `collection_folder_create` | `name`, `cover?` | `FavoriteFolder` | 新建收藏夹；默认夹由装配保证，不可手建同名 |
| `collection_folder_rename` | `id`, `name` | `CommandOutcome` | 默认夹也可改名 |
| `collection_folder_delete` | `id` | `CommandOutcome` | **默认夹不可删** |
| `collection_folder_set_cover` | `id`, `cover` | `CommandOutcome` | 封面为曲目封面 URL 或压缩后的 data URI |
| `favorite_add_to` | `track`, `folderId` | `CommandOutcome` | 加入指定夹；一首曲目可属于多个夹 |
| `favorite_remove_from` | `id`, `folderId` | `CommandOutcome` | 只从该夹移出，不影响其它夹 |
| `favorite_folders_of` | `id` | `string[]` | 该曲所属的收藏夹 id，供长按弹窗标「已在此夹」 |
| `playlist_create_with` | `name`, `cover?` | `Playlist` | 新建带名称与封面的歌单（默认为空） |
| `playlist_set_cover` | `id`, `cover` | `CommandOutcome` | 修改既有歌单封面 |

> 音乐库仍是单一《音乐库.json》：`LibraryBook` 新增 `folders`，旧 `favorites` 字段只作**迁移输入**，装配时由 `ensure_default_folder` 一次性并入默认夹并落盘。`Playlist.cover` 与 `FavoriteFolder.cover` 同源（曲目封面或用户上传压缩图）。歌单与收藏夹**互相独立**：歌单里的曲目不必是收藏曲目。

## 33 条已接命令与对应显式控件（历史代次记录）

- **播放/取链（12）**：播放队列/播放选中首、播放/继续、暂停、停止、上一首、下一首、抓取所选版本直链、当前曲解析直链、歌词、刷新播放状态、同步媒体会话、查看 MPRIS 数据。
- **收藏（2）**：收藏所选、取消收藏所选（均只作用于显式选中的曲目；当前曲另有收藏按钮）。
- **歌单（10）**：新建、重命名、删除、加入所选、播放歌单、移除所选、导出 XSPF、导出 M3U8、导入 XSPF、导入 M3U8。选中歌单即可看曲，播放/追加/移除均用明确按钮。
- **库状态（2）**：刷新统计、库就绪检查。
- 未直接调用的 `favorite_has` 是单曲布尔查询、`playlist_detail` 是单歌单查询，界面已有完整列表无需重复请求；后端仍保留并测试。
- 播放会话、收藏和歌单修改均以 Rust 返回值为准；前端不会在调用失败时伪报成功。搜索复用 `trial_dual`，九个音源逐源返回候选或具体失败原因。
- **本代次界面口径**：上述「收藏所选/加入所选/选中」等控件已在交互改造中移除；当前为「三角形直接播放 + 一键播放 + 心形 toggle + 长按选夹 + 加入歌单菜单 + 我的歌单/收藏夹卡片」，详见 `docs/整套重做说明.md`。

## 公共数据结构

```jsonc
// TrackRef（所有曲目入参/歌单条目）
{
  "id": "qq:001J",       // <key>:<上游id>，可直接喂 player_resolve
  "title": "", "artist": "", "album": "",
  "duration": 0.0,       // 秒；未知为 0，不伪造
  "cover": "", "source": "", "sourceId": "",
  "url": ""              // 可播放直链；空串表示未解析，不拼造 URL
}

// ResolvedLinkDto
{ "url": "", "ext": "", "bitrate": 0, "level": "", "expiresAt": "" }

// PlayerSnapshot（关键字段）
{ "playbackStatus": "Playing", "playbackState": "playing",
  "loopStatus": "None", "shuffle": false, "volume": 1.0, "rate": 1.0,
  "positionUs": 0, "index": 0, "queueLength": 1, "current": { /* TrackRef */ },
  "metadata": { "mpris:trackid": "/org/songgrab/track/..." },
  "mediaMetadata": { "title": "", "artwork": [{ "src": "" }] },
  "positionState": { "duration": 215.5, "position": 2.0, "playbackRate": 1.0 } }
```

## 实际播放顺序（`src/player.js`）

1. 点「开始播放」或「播放选中」：确定队列 → `player_set_queue` 记录顺序、当前下标与播放状态。
2. `player_resolve` 取真实播放地址 → 校验只接受 http(s) → 写入 `<audio id="plAudio">.src` 并设置音量/倍速。
3. 先调用 WebView 的 `audio.play()`；成功后才驱动 `<audio>` 的播放事件并调用 `player_play` 同步状态。自动播放被拒、链接过期、解码失败或网络错误会显示具体原因，不假报正在播放。
4. 暂停/继续/拖动进度/静音/音量/倍速直接控制同一个 `<audio>`；上一首、下一首、曲终和循环由前端加载对应曲目，后端状态机负责次序与历史。
5. 手动停止只停当前播放并保留队列；清空队列另发空 `player_set_queue`；切回下载页不停止也不取消正在加载的歌曲。
6. `navigator.mediaSession` 仅在浏览器对象存在时尝试设置元数据、状态和动作处理器；`playbackState` 在 playing/pause/ended/error 等状态切换时同步，`setPositionState` 在播放节流、seeked、倍速与时长变化时更新；动作处理器一次性安装 8 项标准动作（play/pause/stop/previoustrack/nexttrack/seekto/seekbackward/seekforward）。是否显示到系统媒体浮层取决于 WebView，不由本程序保证。`player_mpris` 只在界面显示数据结构，未注册 D-Bus。

后端 35 条命令本身仍不直接操作声卡；声音由前端 WebView `<audio>` 输出。未引入 rodio、WinRT MediaPlayer、cpal 或其它依赖。详见 `docs/MUSIC_FEATURES.md` 第 2 节。

## F. `stream_proxy`（第 35 条，社区流代理口径）

| 项 | 内容 |
|---|---|
| 命令 | `stream_proxy()` → `StreamProxyDto { ok, base, token, port }` |
| 作用 | 只读 L6 在 `setup` 里装配的全局代理状态；未启动时 `ok=false`，前端如实退回原直链 |
| 背景 | `Referer` 是 forbidden request header，前端 `<audio>` 无法设置；B站音频 CDN 要求 `Referer: https://www.bilibili.com/`，直喂会得到 `MEDIA_ERR_SRC_NOT_SUPPORTED` |
| 实现 | `l1/stream_proxy.rs`：只绑 `127.0.0.1:0`，路径带一次性 token；用既有 `ureq` 注入 UA/Referer/Cookie，转发 `Range` 与 `Content-Type`/`Content-Range`，流式转发不整段落盘 |
| 前端 | `player.js` 的 `ensureStreamProxy()` 首次播放时取一次，`toPlayableUrl()` 生成 `<base>/<token>?u=<encoded>` |

零新增 crate、不开固定端口、代理失败不阻断主程序启动；真机播放效果属信息不足（需实机验证）。

## G. 桌面形态补齐新增 13 条（全仓 83 → 96）

| 命令 | 入参 | 语义 |
|---|---|---|
| `mini_window_enter` | — | 缩窗 360×200、置顶、去边框、禁缩放、恢复持久化位置，返回窗口态 |
| `mini_window_exit` | — | 记录迷你位置，按进入前快照还原尺寸/位置/装饰/缩放/置顶 |
| `mini_window_drag` | — | Rust 侧 `start_dragging()`，供无边框窗口的封面拖拽把手调用 |
| `mini_window_state` | — | 读真实窗口 `inner_size` / `outer_position` 与进程内迷你标记，供前端启动同步 |
| `desktop_lyric_toggle` | `enabled: Option<bool>` | 创建/显示/隐藏 `desktop-lyric` 浮窗，并 `emit_to("main","sg-desktop-lyric-state", open)` 定向回写主窗口状态 |
| `desktop_lyric_drag` | — | 歌词浮窗 `start_dragging()` |
| `desktop_lyric_sync` | `text, index, title, artist` | `emit_to(LYRIC_LABEL,"sg-lyric-push",…)` 定向推送歌词与高亮行，不广播 |
| `desktop_lyric_state` | — | 浮窗当前是否可见，供前端启动同步 |
| `local_scan` | `dir: String` | 扫描显式目录（深度 6 / 2000 文件上限，不跟符号链接目录），返回本地曲目 DTO |
| `local_write_tags` | `path, title, artist, album` | lofty 写回标签并回读校验（trim 后比较） |
| `local_allow_dir` | `dir: String` | 运行时 `asset_protocol_scope().allow_directory`，使 `convertFileSrc` 可寻址 |
| `queue_reorder` | `order: Vec<String>` | 校验 id 集合一致后重排 `PlayerState.queue`，保持当前曲目不变 |
| `global_shortcut_state` | — | 返回 5 条 OS 快捷键 action 声明清单（不等于已注册成功） |

事件通道：`sg-global-shortcut`（Rust → 前端，action 字符串）、`sg-desktop-lyric-state`（Rust → main，窗口态 bool）、`sg-lyric-push`（main → `desktop-lyric`，歌词信封）。全部用定向事件，不广播到无关 webview。

行为门禁：`tests/verify_desktop_behavior.cjs` + `tests/test_desktop_behavior.py` 在 jsdom 实跑事件链，并注入 17 组语义回归自证敏感；不靠源码字符串包含判完成。

快捷键（应用内 `PLAYER_SHORTCUTS` 与 OS 全局 `SHORTCUT_BINDINGS`）的完整键位、权威依据、范围边界与三方契约重放见 `docs/SHORTCUTS.md`；本轮不新增命令，96 条命令面不变。
