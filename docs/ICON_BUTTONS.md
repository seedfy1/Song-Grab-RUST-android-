# 图形按钮替换说明（两个模式）

## 做了什么

把 **下载模式 `#downloadView`** 与 **听歌模式 `#playerView`** 里的动作型文字按钮，替换成与「棱光 · Rimlit Material + 小球」主题一致的图形按钮，共 **57 个**（详情页代次：新增打开/关闭详情页与控制栏折叠按钮；补收藏夹重命名入口）：

| 模式 | 数量 | 代表 |
|---|---|---|
| 下载模式 | 16 | 试搜（放大镜）、全部确认（双勾）、跳过未确认（跳过）、复制结果（复制）、清空结果（垃圾桶）、停止/暂停、收起（可翻转箭头）、开始下载（**既有 `ball_icon.png` 小球**，圆形主按钮） |
| 听歌模式 | 37 | 播放/暂停合一按钮（双态图形）、停止/上一首/下一首（标准播放控制图形）、收藏（星）、新建歌单（加号）、导出/导入、解析直链（链条）、歌词（文本行）、随机（交叉箭头）、静音（喇叭/喇叭斜线） |

完整 `id → 图标 → 原文字` 对照见 `docs/icon-button-map.txt`。

**图2 还原项**：`打开保存目录`（`btnOpenOut`）与 `浏览`（`btnBrowse`）两个文件夹图标按钮已还原为文字按钮——两者语义相近、图标相同，纯图标无法区分，文字更不容易误点；对应的 `ico-folder` symbol 一并删除。

**图形选取**：37 个内联 SVG symbol（细描边、圆角端点、`stroke="currentColor"`、24×24 网格），统一风格呼应棱光档的「标准材质 + Vibrancy + 边缘光学」；`html[data-material="rimlit"]` 下才给图形加方向性边缘高光，其余三档保持中性。主按钮不另造图标，沿用主题自带的小球位图；设置齿轮沿用 `icon_gear_64.png` 的语义（两视图设置按钮统一沿用该位图，不再用齿轮 SVG）。

## 参考的权威资料与落点

| 资料 | 落点 |
|---|---|
| **WAI-ARIA APG Button Pattern / Providing Accessible Names**、**WCAG 2.2 ARIA14**、**WCAG SC 4.1.2 Name, Role, Value**、**MDN `aria-label` / 可访问名称** | 每个图形按钮都有 `aria-label` + 视觉隐藏文本 `.sg-sr`（`clip-path:inset(50%)` 而非 `display:none`），两者同值；图标 `<svg aria-hidden="true" focusable="false">` 不进可访问树、不抢焦点；`title` 作无 JS 兜底（运行时移除以免双份提示）、`data-tip` 作浮层文案。CSS 生成内容（`::after`）只做视觉提示，**不作为命名来源**（MDN/APG 与 `button-name` 规则：CSS 生成内容不能命名按钮） |
| **WCAG 2.2 SC 2.5.8 Target Size (Minimum)**、W3C Technique C42 | 图形按钮最小 32×32 CSS px（大于 24×24 底线）；`#playerView` 播放控制行 36×36；主播放与小球按钮 48×48 |
| **Material Design 触摸目标尺寸**（建议 ≥48dp，视觉图标可小于触摸目标） | 主播放/小球按钮给 48×48；桌面 WebView 鼠标为主，未做移动端触摸实机验证 |
| **Nielsen Norman Group（图标可用性 / info tips）**、**WAI-ARIA tooltip 模式要点** | tooltip 在 `:hover` **与键盘 focus** 都出现（键盘可达）；tooltip 由 `main.js` 提升到 `<body>` 下的 `position:fixed` 浮层，避免被 `overflow:hidden` 容器裁剪；文案即原按钮文字，不重复、不藏必要信息；**选项/数值型控件一律不图形化**（倍速 0.5×、音质档位、循环模式、主题/材质/壁纸、四个导航标签），因为「完成任务必需的信息不能塞进 tooltip」 |
| **WAI-ARIA `aria-pressed`（toggle 语义）** | 随机、静音、循环沿用 `aria-pressed`；静音的图标随状态在 `#ico-volume` 与 `#ico-volume-off` 间切换；主播放/暂停合一按钮 `#plBtnPlay` 以 `aria-pressed` 表示播放态，暂停态深色描边 + 播放三角、播放态蓝色实心 + 暂停双竖条，图标与可访问名称同步切换（参考 WAI-ARIA APG Button Pattern、MDN `aria-pressed` 与常见大厂音乐播放器双态主按钮，52×52 超过 WCAG 2.5.5 的 44×44） |
| **SVG 无障碍实践**（`aria-hidden` + `focusable="false"`）、**Windows 高对比 / `forced-colors`**、`prefers-reduced-motion` | 新样式表含 `@media (forced-colors: active)`（用 `CanvasText`/`Highlight`、禁用自绘高光与滤镜）与 `@media (prefers-reduced-motion: reduce)`（禁用过渡与 hover 位移） |

## 实现约束（为什么这样改）

- **不动生成产物**：`style.css` 首行声明是生成产物、`player.css` 为既有独立样式，二者逐字节未改；新增 `src/icon-buttons.css` 在两者之后引入。
- **不动任何 id / 原有 class / 事件绑定 / JS 文字映射**：只追加 `sg-ico-btn`（主播放再加 `sg-ico-btn-lg`）与 `data-tip/title/aria-label`，并把原文字包进 `.sg-sr`。`main.js` 的右键菜单动作表（`['复制结果', 'btnCopyResult']` 等）与 `player.js` 的 `on('...')` 绑定保持原样，因此既有静态断言全部仍通过。
- **动态文字不再覆盖图标**：`bindFold` 原来写 `btn.textContent = '展开'/'收起'` 会把 `<svg>` 冲掉；`updateVolumeUI` 写 `mute.textContent`、`updateRepeatUI` 写 `sh.textContent` 同理。改为 `setIconButtonLabel` / `setIcoLabel`，同步写 `.sg-sr`、`aria-label`、`title`、`data-tip`；折叠箭头用 `.is-folded` 翻转，静音用 `<use href>` 换图标。

## 未替换 / 保留文字的项

- 两模式共用的设置弹窗（`dlgSettings`）与二维码弹窗里的动作按钮（导入 Cookie、扫码登录、词条增删/上移下移、保存、说明、更新、诊断、跳转到播放器等）；
- 所有 `sg-qopt` / `sg-tab` 选项与分段控件（音质、主题、材质、壁纸、倍速、循环、导航标签、音源开关）——数值与档位语义无法用图标无损表达；
- 顶栏 `btnGear` 本来就是 `icon_gear_64.png` 图形按钮，保留原样并纳入同一边缘光风格；
- 右键菜单项与列表行内动态生成的按钮，仍是文字。

## 验证

- 既有 4 套静态断言 + 新增 `tests/test_icon_buttons_static.py`（30 项）全部通过；`node --check` 两个 JS 通过；jsdom 实跑 57 个按钮结构与动态文字同步；37 个 symbol 中所有静态 `use` 均已定义（3 个由 JS 动态切换），`#ico-volume-off` 由 `player.js` 动态切换。

## 信息不足（如实标注）

- 未编译 Rust、未运行 `songgrab.exe`、未开窗截图：**真机 WebView2 里图标观感、`drop-shadow` 合成性能、Vibrancy 边缘光效果未目视核对**。
- tooltip 已改为 body 层浮层（`role="tooltip"` + `aria-describedby` + Esc 关闭），不再受祖先 `overflow:hidden` 裁剪；**真机 WebView2 里的定位与观感未目视核对**。
- 48×48 触摸目标按 Material 建议取值，**未做触控设备实机验证**；WCAG 2.5.5（44×44，AAA）未逐项审计。
- 图标语义是「动作 → 通用图形」的映射，未做用户图标识别度测试（NNGroup 指出纯图标存在歧义风险，故保留了 sr 文本、tooltip 与数值型文字控件）。
- 本轮未改 Rust 后端、命令注册、sidecar 与音乐功能层；歌单链接解析工具仍是独立 CLI，未接进主程序。


## 图形按钮复查（详情页代次）

主体两视图动作按钮 **57 个全部图形化，无漏替换**。修掉 4 类问题：映射表 `folder-plus` → `collection-add` 失真；删孤立 `ico-gear` / `ico-list-plus`；新增 `ico-image` / `ico-image-up` 拆开「用曲目封面/上传封面」与 `data`/`import` 的跨语义复用；为详情页补 `ico-expand` / `ico-chevron-down`。

登记保留项（非漏替换）：设置/二维码/说明弹窗内约 25 个文字按钮（紧凑表单，按 NNGroup 不把必需信息藏进 tooltip）、用户明令还原的 `btnOpenOut`/`btnBrowse`、以及 `sg-tab`/`sg-qopt`/材质与音质等选项型控件。同语义族复用（`refresh`×4、`trash`×4、`chevron-up`×3、`import`×3、`play`×2）逐组核对合理；`ico-download` 近似重复未回潮。详见 `docs/详情页与图标复查说明.md`。

## 图标现代化（详情页之后代次）

按 Lucide 规范把全库 34 个 symbol 的描边从 1.7 锁死到 **2px**、圆角归一（大形状 2 / 小形状 1）、坐标网格化并守 1px 安全区；按 Material Symbols **FILL 轴**把 `play/pause/stop/prev/next` 五个主传输图标改为实心（filled = 主操作/active），其余保持描边。重点重画 16 个：`heart` 平滑贝塞尔、`sync` 双向箭头、`link` 三段链条、`data` 数据库、`refresh`/`shuffle` 标准网格、`search` Lucide 官方几何、`volume`/`volume-off` 共享喇叭、`expand` 对角双箭头、`skip` 改双 chevron（避免与 `next` 近似重复）。另修 `.sg-ico-btn.is-fav` 设在 `<svg>` 上被 `<g fill="none">` 覆盖、导致红心实际不变红的缺陷。

权威依据与逐项清单、离屏渲染实测（34/34 墨迹边界 1.5–22.5，符合 1px 安全区）见 `docs/图标现代化说明.md`。现行口径（源码实测）：59 按钮 / 38 symbol / 映射表 59 行；由 `tests/test_build_gate_static.py` 与 `docs/交付校验.md` 实时重算锁定。
