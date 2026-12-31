# 在线音乐播放 / 歌单 / 收藏 · 标准对齐与界面落地说明

> 后端能力已接到显式听歌界面：`src/player.js` 直接控制 `src/index.html` 里的真实 `<audio id="plAudio">`，`src/player.css` 提供播放器样式；`src/main.js` 在保留下载流程的基础上补了结果封面缩略图、纯图形直接播放按钮与视图切换。默认仍是原来的下载界面，不会自动播放或弹出新窗口。
> `src-tauri/src/l0/library.rs`、`src-tauri/src/l1/library_store.rs`、`src-tauri/src/l5/music_commands.rs` 属于后端；`tauri.conf.json` 与 `capabilities/default.json` 未改。播放列表与收藏写入程序目录《音乐库.json》。
> 参考权威资料实现，不自行发明协议；每条对齐都注明出处与「做到了什么、没做到什么」。界面能用、脚本可验证，不等同于已在真实声卡/系统媒体控件上验过。

## 1. 权威资料与本包落点

| 标准 / 资料 | 关键规定 | 本包落点 | 未做到（如实） |
|---|---|---|---|
| MPRIS `MediaPlayer2.Player`（freedesktop.org Specifications） | `PlaybackStatus` = Playing/Paused/Stopped；`LoopStatus` = None/Track/Playlist；`Shuffle` 布尔表示「以其它顺序推进」；`Metadata` 至少含 `mpris:trackid`；`Position`/`Seeked` 单位微秒；`Rate` 不得为 0 | `l0/library.rs::PlayerState` 全量实现这 8 项语义；`player_mpris` 命令输出 `PlaybackStatus`/`LoopStatus`/`Shuffle`/`Volume`/`Rate`/`Position`/`Metadata` + `Can*` 能力位 | **未接 D-Bus**，进程不会出现在系统媒体控制里；`Shuffle` 是确定性顺序重排（旋转一格），不是随机洗牌，不等概率 |
| Media Session API（MDN / W3C） | `playbackState` = none/paused/playing；`MediaMetadata` 带 title/artist/album/artwork；`setPositionState({duration, position, playbackRate})`，position 不得负、不得大于 duration，playbackRate 不得为 0 | `PlayerState::playback_state()`、`media_metadata()`、`position_state()`；`player_media_session` 给出三块数据；`player.js` 在 `navigator.mediaSession` 可用时尝试写入元数据、播放状态与 8 项标准动作（`play/pause/stop/previoustrack/nexttrack/seekto/seekbackward/seekforward`），在状态切换时同步 `playbackState`、在节流/seek/倍速/时长变化时更新 `setPositionState`，并在后台校验位置不越界 | WebView2 是否实际提供该 API、系统媒体浮层是否显示无法由脚本保证；**未用 WinRT 或 D-Bus 注册系统媒体控件** |
| SMTC / MediaPlaybackList（Microsoft Learn） | 使用 `MediaPlayer` 的应用自动与系统媒体传输控件集成；`MediaPlaybackList` 把播放列表交给播放器 | `playlist_to_queue` 把歌单曲目序列送进播放队列，形状对标列表交接；`player_mpris` / `player_media_session` 提供对接数据面 | 未用 WinRT `MediaPlayer`，**Windows 锁屏/任务栏媒体控件不会出现**；手动 SMTC 集成未实现 |
| OpenSubsonic `getStarred` | `starred` 返回带 `starred` 时间戳的 song/album/artist 列表 | `Favorite { track, starred_at }`，`favorite_list` 返回收藏数组；时间戳为 UTC 秒精度 RFC3339 形状 | 只做**曲目级**收藏，未做专辑/艺人收藏；未实现 Subsonic HTTP 服务端 |
| MPD protocol（musicpd.org） | stored playlist 按名称寻址、曲目有序；sticker 依附 `song` URI 存任意附加元数据 | `Playlist { id, name, created_at, updated_at, tracks }`；`LibraryBook` 单文件；`playlist_*` 命令族 | 未实现 MPD 协议服务端、sticker 数据库、跨客户端共享；歌单曲目同 id 不重复追加（比 MPD 更严格，属本包选择） |
| XSPF v1（xspf.org Quick Start） | `<?xml version="1.0" encoding="UTF-8"?>` + `playlist version="1" xmlns="http://xspf.org/ns/0/"` + `trackList/track/location`；MIME `application/xspf+xml`；`duration` 毫秒；元数据 title/creator/album/image | `to_xspf` / `parse_xspf`、`playlist_export_xspf` / `playlist_import_xspf` | 解析器只认扁平 `<track>` 子集，**不支持**命名空间变化、`<extension>`、嵌套 meta、相对 URL 解析；未做 MIME/HTTP 响应 |
| 扩展 M3U / M3U8 文本播放列表 | `#EXTM3U` 头、`#EXTINF:<秒>,<显示名>` + 资源行；UTF-8 编码 | `to_m3u8` / `parse_m3u8`、`playlist_export_m3u8` / `playlist_import_m3u8` | 这里指 **UTF-8 编码的 M3U 播放列表**，不是 Apple HLS 的 m3u8 索引（`#EXT-X-*` 标签未实现），二者常被混称 |
| Tauri v2 `path` API | `appLocalDataDir()` 解析为 `${localDataDir}/${identifier}`，可被 `app > appDirectoriesOverride` 覆盖 | `LibraryStore::in_dir(dir)` 支持外部传入数据目录 | 默认仍取 `l0::config::app_root()`（与既有 `cookies.txt` / `netease_cookie.txt` / `source_cookies.json` 同目录）；**未改用 appLocalDataDir**，跨用户/跨平台目录行为信息不足，也未硬编码任何用户路径 |
| HTMLImageElement `decode()`（MDN） | `decode()` 返回 Promise，加载并解码完成后兑现；设置 `src` 后才开始加载，适合替换正在显示的图片；异常含请求失败、改变源或数据损坏 | 正在播放封面用两个 `<img>` 槽：新图先放非活跃槽并 `decode()`，成功才切 `is-active`；缓存命中以 `complete && naturalWidth > 0` 提前判定，旧解码器回退 `load/error`；结果缩略图先挂载后设源，`load` 后才淡入 | jsdom 只模拟解码/加载事件；真实 WebView2 的缓存命中、解码耗时、图片防盗链/格式兼容未实机计时或目视 |
| WAI-ARIA APG Button Pattern | 按钮应有可访问名称；纯图标按钮可由 `aria-label` 提供；切换按钮用 `aria-pressed` 表达按下与否，标签文本不随状态改写；原生 button 自带 Enter/Space | 直接播放用原生 `<button type="button">`、SVG `aria-hidden="true" focusable="false"`，按钮用 `aria-label/title` 说明「直接播放：歌名 — 歌手」；听歌列表选择行改为 `aria-pressed`，播放图标是旁侧兄弟按钮，不嵌套交互控件 | 未用读屏软件做真实语音/焦点顺序验收；下载候选外层仍是既有可点击 div，焦点通过原生图标按钮可到达 |
| WCAG 2.2 2.5.5 Target Size (Enhanced, AAA) / 2.5.8 (Minimum, AA) | 指针目标至少 44×44 CSS 像素（增强级），最低级为 24×24 CSS 像素 | `.sg-icon-btn` 明确 `44px×44px`、`min-width/min-height:44px`，候选行与听歌行、`prefers-reduced-motion`、forced-colors 回退统一；主题色/边框沿用原四档 | 声明尺寸来自 CSS 静态核对，不等于已在各缩放比例/触控设备上实测命中面积；项目其他旧控件未借此宣称全面符合 WCAG |

## 2. 在线播放链路（已接入 WebView `<audio>`）

既有能力已复用，本轮**没有新增网络栈、没有新增依赖、没有复制档位阶梯**：

```
试搜得到候选 → 转 TrackRef（id 为内置源原 id 或 sidecar `<key>:<id>`）
  → 显式选择/播放队列 → player_set_queue → PlayerState 状态机
  → player_resolve → L4 SourceRouter::resolve_link（九源路由，L2 LinkResolver trait）
  → 校验可播放直链 ResolvedLinkDto{url,ext,bitrate,level,expiresAt}
  → <audio id="plAudio"> 播放/暂停/跳转/音量/静音/倍速 → 真实音频输出路径
  → audio 事件驱动进度与界面；播放成功后才向后端 player_play 同步
  → player_lyrics → 同一路由的 lyrics（网易已由 l1/netease_lyrics.rs 接线）
```

- **已采用的路径 1（WebView 播放）**：前端真正设置 `audio.src`、调用 `audio.play()/pause()`、写 `currentTime`、`volume`、`muted`、`playbackRate`。上一首/下一首/曲终/单曲循环由前端切换实际音频源；后端只负责队列顺序、历史与状态数据，不直接操作声卡。
- **不是纯状态机界面**：只有 `audio.play()` 成功后才标「正在播放」；若 WebView 拒绝自动播放、URL 过期/为空、格式不支持或网络出错，界面显示具体原因并清理失效地址，不会假装出声。
- **本地回环流代理（修复 `Failed to load because no supported source was found`）**：`Referer` 是 forbidden request header，前端无法设置，而 B站音频 CDN 要求 `Referer: https://www.bilibili.com/`。`l1/stream_proxy.rs` 只绑 `127.0.0.1` 随机端口、路径带一次性 token，用既有 `ureq` 注入 UA/Referer/Cookie 并转发 `Range` 与 `Content-Type`；`player.js` 经 `stream_proxy` 命令取装配态，把直链换成本地代理 URL。这是社区处理防盗链音频的通行形态，也是 Tauri 官方所述「Windows WebView2 无自定义 scheme 支持、Rust 侧需提供 Content-Type 与 Range 支持」的落地方式。
- **两模式结果封面（2026-12-26）**：下载界面每个候选和听歌界面全部列表行（搜索结果、队列、收藏、歌单）都显示 44–46px 圆角封面缩略图，底层是内联音乐符号 SVG。封面地址只接受 `http(s)` 或协议相对 `//`（B站搜索会返回 `//i0.hdslb.com/...`，规范化补 `https:`），其余空值/非法协议不设置 `src`。在 Windows WebView2 中直接加载受防盗链保护的图床可能失败，因此复用 `stream_proxy`：主脚本首次试搜前/单首重搜前经公开命令桥查询代理装配态，校验回环地址、有效端口、十六进制 token 后才拼 `<base>/<token>?u=<编码后的封面 URL>`；查询暂时失败会清掉缓存以便下次重试，真不可用才如实退回原 https 地址并显示符号占位。`stream_proxy.rs` 对 `hdslb.com` 图床只注入 `Referer: https://www.bilibili.com/`、不转发登录 Cookie，并为 jpg/png/webp/gif 提供图片 Content-Type。缩略图均 `alt=""`/`aria-hidden="true"` 属装饰（旁边已有歌名），`loading="lazy" decoding="async" draggable="false"`；仅在图片触发 `load` 或已 `complete && naturalWidth > 0` 时加 `.is-loaded` 淡入，失败保留底层符号，不出现破图。听歌行缩略图由 `makeThumb` 生成，`toPlayableUrl` 走同一代理；列表重绘（含 `playing` 事件）会重新挂载带代理地址的 `img`。
- **播放开始封面不消失**：正在播放大封面使用 `#plCover` / `#plCoverNext` 双槽交叉换图，参考社区 [ryokun6/ryos PR #1263](https://github.com/ryokun6/ryos/pull/1263) 的经验（旧图保持在位，新图装到非活跃槽，成功后再切换）。`coverFor` 用 `coverToken` 与当前曲目 id 拒绝过期回调；新封面 `decode()`/缓存命中成功才把 `.is-active` 与 `has-cover` 切到新槽，旧槽延迟 250ms 才释放；同一 URL 重复渲染直接保留当前槽；切到无封面曲才清除旧图显示「暂无封面」；新图失败且有旧图时不清掉旧图，无旧图才显示占位。`navigator.mediaSession` artwork 也使用规范化后的可播放封面地址，不直接把协议相对串交给浏览器。
- **直接播放用纯图形按钮**：下载候选与听歌列表的播放按钮是原生 `<button type="button">`，外观复用 `.sg-btn .sg-btn-sm` 并只放内联 SVG（`aria-hidden="true" focusable="false"`），没有可见文字；用 `aria-label` 与 `title` 提供「直接播放：歌名 — 歌手」这一可访问名称与悬停提示。图标是 Material 风格的音乐符号（装饰占位）与播放三角（操作），不是字体图标依赖。下载模式点击候选图标只播放该候选，不改变 `confirmed/chosen`，也不误展开试听；经 `window.SGPlayer.playSong(song)` → `playSongFromDownload` 校验 id/标题 → 切到听歌视图 → 以单曲队列调用真实解析/`audio.play()`。听歌模式每个列表行是独立兄弟按钮：左边 `.pl-row` 只展示曲目信息（本轮移除单击选中机制），右侧一组图形按钮提供下载、心形收藏与 `.pl-row-play` 直接播放；不嵌套 interactive 元素。播放以点击行的下标为起点，当前列表作为队列保留（收藏先构建本地队列），后端 `player_set_queue` 的 `start` 指向所点行，只解析/播放所点曲；整批播放由独立的「一键播放」按钮承担（仅搜索结果/播放队列/我的收藏三个列表生效），不与单曲直接播放混用。下载失败/听歌调用失败按原错误路径如实提示。
- **失败重试不留坏缓存**：`audio.play()` 的 catch 与 `audio` 的 `error` 事件同口径，都会 `state.resolved.delete(...)`；点「播放」重试会重新解析直链，不会命中此前缓存的失效地址。错误信息优先用 `mediaErrorText()` 的中文说明，英文原文留在 console 便于排查。
- **信息不足的边界**：本机验证使用模拟的 Tauri 调用与 jsdom 的假 `<audio>`/假图片解码（验证控件会真实调用上述方法、代理 URL 与后端命令、事件委托与状态更新）；**未在同一会话中人工听音或确认输出设备/音量**，也没有在真实 WebView2 中目视封面切换、实际拉取图床或测试屏幕阅读器。真实音质、不同源的 CORS/Region/DRM/防盗链限制、音频/图片格式支持与各站登录态，以真实 WebView 播放时的错误提示与实际观感为准。某源直链失效时可点「解析当前直链」重试。
- **尚未采用的路径**：Rust 侧 `rodio`/`cpal` 与 WinRT `MediaPlayer`/SMTC 均未引入；MPRIS 仅数据面。Media Session 的浏览器侧调用并不等于系统媒体中心已集成。
- `docs.rs` 的 rodio 文档说明 `Sink::append` 把音源加入队列、`play/pause/stop/volume` 可控；这是后续可选路径 2 的依据，本包仍未引入。

## 3. 持久化设计

- 单一文件《音乐库.json》，结构 `LibraryBook { version, favorites: BTreeMap, playlists: BTreeMap }`；沿用 `l1/store.rs` 的**临时文件 + 原子改名**惯例（失败清理 `.tmp`，不破坏原文件）。
- 收藏/歌单/曲目全部是本地元数据，**不含 Cookie、不含密码、不含直链签名参数**（`TrackRef.url` 若由调用方填入直链，会随歌单导出到 XSPF/M3U8，属调用方选择，文档已提示）。
- `now_stamp()` 用 Unix 纪元秒做公历换算（Howard Hinnant `civil_from_days`），不引入 chrono/time crate；精度秒、UTC，仅作时间标记。
- 锁中毒统一 `unwrap_or_else(|poisoned| poisoned.into_inner())`，与 `lib.rs` 现有口径一致；`RUST_RULES.md` 禁止非测试代码 `unwrap`/`expect`，新增文件已遵守。

## 4. 能力如实标注

- 九音源「都装配了」≠「九源都能搜到」；取链与歌词的线上可用性沿用 `docs/CAPABILITY.md` 的最终口径，不外推。原下载探测记录见 `下载试听/README.md`（如有）与最终交付说明；历史 `多源整合检查报告.md` 是早期 13 源核查，不回改。
- `player_resolve` 的真实成功率、直链有效期、CDN 可达性、不同账号/地区可在真实播放时变化：**不作保证**；浏览器 `<audio>` 受同源/CORS/混合内容/被拒绝自动播放等限制，不能仅凭接口返回 200 就断言可听。
- `player_set_rate` 的后端只记录数值；前端确实写 WebView `audio.playbackRate`，是否保持音高及实际可用倍速由 WebView 决定。
- 「随机」是确定性轮转（把遍历顺序旋转一位），不是随机洗牌；按钮文案为「随机轮转」。播放顺序、收藏、新建/改名/删除导入导出歌单、加入/移除、切换队列可操作，但跨设备同步、系统媒体键接管未实现。
- `playlist_import_xspf` 只解析本工具导出的最小子集；导入其它播放器的 XSPF 可能丢字段，属信息不足。
- 多实例并发写同一《音乐库.json》未做文件锁，行为信息不足。

## 5. 独立自检修正记录（本轮已修）

一轮完全独立复核后，以下 4 项已修并固化进静态断言 N32–N35：

| 发现 | 修法 |
|---|---|
| `TrackRef`/`Favorite`/`Playlist`/`LibraryBook` 含 `f64 duration` 却 `derive(Eq)` → `cargo check` 必报 E0277 | 去掉 `Eq`，保留 `PartialEq` |
| `TrackRef` 缺 `#[serde(rename_all = "camelCase")]`，契约里的 `sourceId` 会被静默丢弃 | 补 camelCase，契约 JSON 示例与代码一致 |
| 导入建单先后两次 `guard()` 依赖 RAII 时序，非可重入 `Mutex` 上有隐患 | 抽出单次持锁的 `create_inner`，建单/导入共用 |
| `set_volume` 用 `clamp` 对 NaN 返回 NaN，与 `set_rate` 的 `is_finite` 不对称 | 非有限值归一到 1.0 |

独立复核当时（仅后端功能层、前端未接入）确认：没有把"计划"写成"已实现"——`player_play` 当时在代码与契约标注为仅状态机，D-Bus / SMTC / Media Session 当时均未接入；MPRIS 微秒与 Rate≠0、Media Session position≤duration、XSPF `trackList` 大写 L 与 duration 毫秒、扩展 M3U 非 HLS 等标准引用与官方原文一致；L0 不依赖 tauri、L5 经 L2 trait 取链。后续接入 WebView `<audio>` 与浏览器 Media Session 尝试，对应当前状态见第 2、4、6 节；MPRIS/SMTC/D-Bus 仍未集成。

## 6. 验证边界（2026-12-26 封面与图形按钮更新）

- 功能层原始源码包在交付者沙盒内没有 `cargo`/`rustc`，所以其历史「未编译、未实机」限制属于当时；合并到本地九源工程后已实际执行 `cargo check/test --lib/clippy/doc`、前端/Go 静态断言和 release 构建，以最终交付汇报的实测结果为准。
- Rust 单测覆盖状态机、洗牌轮转、历史、收藏、歌单、交换格式、流代理令牌/Referer/图片类型等；`src/player.js` 与 `src/main.js` 的命令接线、封面缩略图加载成功/失败回退、双槽正在播放封面不清空、两模式图形按钮直接播放（起点、队列、未误选）以独立 jsdom 模拟测试验证，静态断言 T8–T10、N9、N36–N37 固化语义。模拟证明调用的是实际 DOM 方法、实际代理 URL 和参数，不证明设备能听见声音、真实图床一定可达或肉眼观感已验收。
- **未做**：本次遵守「不开窗验收」，未开真实软件窗口、未人工点按、未联网拉取真实封面、未实机截屏；实际播放器观感/动画流畅度/DPI 下可点击面积、真实声卡听音、系统媒体键/锁屏控制、D-Bus/SMTC 集成、NSIS 安装包、各源付费/版权/失效链接全矩阵均需另验。没有把计划、静态检查或模拟写成实机听感。

## 7. 权威资料链接

- MPRIS Player Interface: https://specifications.freedesktop.org/mpris-spec/latest/Player_Interface.html
- Media Session API: https://developer.mozilla.org/zh-CN/docs/Web/API/Media_Session_API
- MediaSession / MediaMetadata: https://mdn.org.cn/docs/Web/API/MediaSession
- setPositionState: https://mdn.org.cn/en-US/docs/Web/API/MediaSession/setPositionState
- 与系统媒体传输控件集成（SMTC）: https://msdn.microsoft.com/windows/uwp/audio-video-camera/integrate-with-systemmediatransportcontrols
- 手动控制系统媒体传输控件: https://learn.microsoft.com/zh-cn/windows/apps/develop/media-playback/system-media-transport-controls
- OpenSubsonic getStarred: https://opensubsonic.github.io/docs/endpoints/getstarred/
- MPD Protocol: https://musicpd.org/doc/protocol/mpd.1.html
- XSPF Quick Start: http://www.xspf.org/quickstart
- Tauri v2 path API: http://v2.tauri.org.cn/reference/javascript/api/namespacepath
- rodio crate（仅为后续路径 2 的依据，本包未引入）: https://docs.rs/rodio
- 扩展 M3U / HLS m3u8 格式说明: https://m3u8-player.net/en/what-is-m3u8/
- HTMLImageElement.decode()（MDN，已核对 decode Promise 与解码后切换说明）: https://developer.mozilla.org/en-US/docs/Web/API/HTMLImageElement/decode
- ryokun6/ryos PR #1263：双 `<img>` 槽避免封面加载/重绘时闪回占位（开源社区经验，非本程序代码来源）: https://github.com/ryokun6/ryos/pull/1263
- WAI-ARIA APG Button Pattern：可访问名称、切换按钮 aria-pressed 与原生键盘激活: https://www.w3.org/WAI/ARIA/apg/patterns/button/
- WCAG 2.2 SC 2.5.5 Target Size (Enhanced, AAA) 44×44 CSS 像素: https://www.w3.org/WAI/WCAG22/Understanding/target-size-enhanced.html
- WCAG 2.2 SC 2.5.8 Target Size (Minimum, AA) 24×24 CSS 像素: https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html


## 整套重做：我的歌单与多收藏夹

- **我的歌单**：废弃旧「自建歌单」面板，改为可自定义**名称 + 封面**（曲目封面或用户上传；`canvas` 压到 256px 转 data URI 随《音乐库.json》落盘）的卡片式歌单，默认为空。歌单曲目与收藏完全独立。
- **多收藏夹**：`FavoriteFolder` 支持多个夹，每夹独立名称与封面；装配时自动建立唯一默认夹并迁移旧展平收藏，默认夹不可删。一首曲目可属于多个夹，`favorite_list` 展平去重。
- **心形语义**：空心 = 不属于任何夹；单击 = 加入默认夹并变红；再点红心 = 从**所有**夹移出、回到空心。红心不等于「只在某一个夹」。
- **长按**：按住 500ms 弹出「选择收藏夹」浮层（带封面、名称、曲目数、归属状态），用 document 级事件委托实现，列表重渲染不丢监听；触发后抑制紧随的 click，不与单击语义双触发。
- **加入歌单**：返回栏目每一行与「正在播放」详情框各有一个图形按钮，点击弹出「选择要加入的歌单」浮层（同样带封面等详细信息），选中即 `playlist_add_track`；已在该歌单的项禁用。
- 两个浮层均为 `role="menu"` 的 body 级浮层，点击外部或 Esc 关闭；`forced-colors` 与 `prefers-reduced-motion` 降级保留。
- 社区经验对齐：MPD stored playlist 的名称寻址与幂等 `playlistadd`、OpenSubsonic `starred` 时间戳、动态列表的事件委托（避免重渲染后监听失效与重复绑定）、WAI-ARIA `menu`/`menuitem` 与可访问名。


## 详情页（沉浸式 Now Playing）

新增 `#plDetailPage`（WAI-ARIA APG Dialog(Modal)：`role=dialog` + `aria-modal` + `aria-labelledby`、Esc 关闭、焦点圈定与返回）。打开后**只呈现歌词与元数据**：大封面 + 歌手/专辑/音源/时长/码率/格式/收藏/队列位置（字段口径对齐 Media Session `MediaMetadata` 与 MPRIS Metadata），右侧大字歌词与侧栏**同源双写**，复用自动加载与逐字 LRC 清洗。氛围底复用既有封面代理 URL 做模糊放大，不引入取色库。

底部控制栏按 WAI-ARIA Disclosure（`aria-expanded` + `aria-controls`）折叠/展开：默认折叠成一条细条，展开时把**原 `#plDock` 节点**搬进详情页、关闭时归位，因此不复制控件、不丢事件绑定。`prefers-reduced-motion` 与 `forced-colors` 降级保留。未做逐行歌词高亮（时间标签已剥离，不伪高亮）、未做取色与唱片旋转。详见 `docs/详情页与图标复查说明.md`。
