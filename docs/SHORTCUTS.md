# 快捷键设计与按键补齐

## 一、依据（权威 / 开源社区）

| 来源 | 本仓采用 |
|---|---|
| Apple HIG「键盘 / 标准键盘快捷键」 | **不重定义标准快捷键**：Command-F 查找、Command-L 定位地址栏、Tab/Shift-Tab 导航、Esc 取消、Command-A/C/V 等一律不占用；组合键统一 `CommandOrControl+Alt+…` 前缀避开系统保留组合 |
| YouTube / Web 播放器惯例 | `Space` 或 `K` 播放暂停、`/` 聚焦搜索框、方向键 seek |
| VLC 默认键位 | `S` 停止、`P` 上一首、`N` 下一首、`M` 静音、`L` 循环、`Ctrl+↑/↓` 音量 |
| mpv / VLC 速度键 | `[` / `]` 调整播放速度 |
| WAI-ARIA 1.1 `aria-keyshortcuts` | 快捷键标注写进按钮属性，供辅助技术发现；视觉键帽用独立 `aria-hidden` 元素，避免读屏重复播报 |
| Microsoft / 通用桌面惯例 | **破坏性动作不配单键**（清空、删除），避免误触；低频调试/导入导出不配键 |
| Bazel Test Encyclopedia / Pact 契约重放 | 绑定表、动作清单、分派分支三方由 `tests/test_shortcuts_static.py` 重放，改一处必撞断言 |

## 二、历史裁决（必须保留）

- 本仓此前已把「下一首 / 上一首」定为 **D / A**，明确替换 N / B。`KeyN`、`KeyB` 不复活。
- `L` 已归「打开详情页」，所以 VLC 的 `L=循环` 不能照搬；循环改用 `R`（repeat 语义）。
- `M` 是静音，`Space`/方向键的既有语义不变；**紧凑视图已整体移除，`E` 键不分配给任何动作**（不猜着改派）。

## 三、应用内快捷键（播放器视图）

单一事实源：`src/player.js` 的 `PLAYER_SHORTCUTS`（30 条），由 `installPlayerShortcuts()` 分派、`applyShortcutHints()` 写提示。全部为**无修饰单键**；输入框焦点、`Escape`、`ctrl/meta/alt/shift` 组合一律不放行。

### 原有（语义不变）

| 键 | 动作 |
|---|---|
| `Space` | 播放 / 暂停 |
| `A` / `D` | 上一首 / 下一首 |
| `M` | 静音 |
| `L` | 打开详情页 |
| `←` / `→` | 后退 / 前进 5 秒 |
| `↑` / `↓` | 音量 ±5% |
| `Enter`（搜索框） | 执行搜索 |
| `Esc` | 关闭弹窗 / 退出详情页 |

### 本轮补上的「没有快捷键的按键」

| 键 | 按钮 / 动作 | 依据 |
|---|---|---|
| `K` | 播放 / 暂停别名 | YouTube K |
| `S` | 停止（`plBtnStop`） | VLC S |
| `P` | 上一首别名（`plBtnPrev`） | VLC P |
| `F` | 收藏当前（`plBtnFavToggle`） | favorite 语义；不动 Command-F 标准键 |
| `R` | 循环模式轮转（不循环→单曲→列表） | repeat 语义；L 已占 |
| `H` | 随机开关（`plBtnShuffle`） | sHuffle 助记 |
| `G` | 桌面歌词（`plBtnDesktopLyric`） | 中文「歌词」 |
| `W` | 迷你窗口（`plBtnAppleMini`） | Window |
| `I` | 打开详情页别名（`plBtnOpenDetail`） | Info |
| `V` | 频谱（`plBtnSpectrum`） | Visualization |
| `C` | 折叠 / 展开控制台（`plBtnDockToggle`） | Console / Collapse；本仓无字幕功能，不与 YouTube C 冲突 |
| `O` | 选择本地目录（`plBtnLocalDir`） | Open |
| `/` | 聚焦搜索框（`plQuery`） | Web 惯例；不动 Command-F / Command-L |
| `1`–`6` | 切到搜索结果 / 播放队列 / 我的收藏 / 我的歌单 / 最近播放 / 本地音乐 | 数字切页签的桌面惯例（无修饰，不占浏览器 Ctrl+1…8） |
| `[` / `]` | 倍速降 / 升一档 | mpv / VLC |

**可发现性**：按钮挂 `aria-keyshortcuts`，图形按钮另挂 `data-shortcut`；`main.js` 的 body 层 tooltip 把键帽作为独立 `aria-hidden` 元素追加，**`data-tip` / `aria-label` 主体文字一字未改**（例如「一键播放」仍是原说明），`forced-colors` 下有系统色降级。

### 刻意不配键（范围边界）

- **弹窗内按钮**：设置、二维码登录、说明、收藏夹/歌单新建与编辑、标签编辑、右键菜单——对话框有自己的键盘语义（Esc / Enter / Tab），不叠加全局单键。
- **破坏性动作**：清空队列、删除歌单、清空结果、跳过未确认——避免误触（Apple HIG 与通用桌面惯例）。
- **低频 / 调试类**：导入导出 XSPF/M3U8、复制结果、解析直链、媒体会话/MPRIS 检视、刷新库、下载模式按钮——配键只会挤占键位且无肌肉记忆收益。
- **选项型控件**：倍速档、循环档、音效预设、定时关闭、音质档、导航标签——已有直接点击与 `[`/`]`、`R`、`1`–`6` 的快捷通道，不为每个选项单配键。
- 「一键播放」保持按钮点击（批量动作不配单键，避免与 `Space`/`K` 的播放暂停混淆）。

## 四、OS 全局快捷键（5 → 9）

`src-tauri/src/l6_shortcuts.rs` 的 `SHORTCUT_BINDINGS` / `SHORTCUT_ACTIONS`，与 `src/player.js` 的 `GLOBAL_ACTIONS` / `handleGlobalShortcut` 一一对应，统一 `CommandOrControl+Alt+` 前缀：

| 绑定 | action | 状态 |
|---|---|---|
| `+P` | `toggle-play` | 原有 |
| `+Left` / `+Right` | `previous` / `next` | 原有 |
| `+L` | `desktop-lyric` | 原有 |
| `+M` | `mini-window` | 原有 |
| `+S` | `stop` | **新增** |
| `+Up` / `+Down` | `volume-up` / `volume-down` | **新增** |
| `+F` | `favorite` | **新增** |

注册失败逐条留痕、不阻断启动；`global_shortcut_state` 返回声明清单，不等于注册成功（Tauri 官方文档口径）。

## 五、验证

- `tests/test_shortcuts_static.py`：表结构 30 条、紧凑视图入口反向锁、code 合法且无重复、按钮 id 实存、每个 action 有分派分支、9 条绑定三方集合一致、可发现性与保留键约束、文档口径。
- `tests/verify_desktop_behavior.cjs` + `tests/test_desktop_behavior.py` 的 E 组：jsdom 真实派发 `keydown`，验证停止/随机/循环/倍速/切页签/聚焦搜索/控制台折叠各产生预期命令或状态，输入框焦点与 ctrl/shift 组合不触发，`aria-keyshortcuts` 聚合值正确。
- `tests/test_gapless_shortcut_static.py` S03/S04、`test_player_interaction_static.py` G5、`test_window_mini_static.py` W02 已按新代次**改写而非删减**。

**信息不足**：未编译、未真机 WebView2 开窗；全局快捷键被其它程序占用、不同键盘布局下 `Slash`/`BracketLeft` 的 `code` 映射、真机 tooltip 键帽观感均无实测，属源码级与 jsdom 语义复刻结论。
