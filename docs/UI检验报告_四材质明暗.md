# 四档材质 × 明暗分色 UI 检验报告

> 基准：`肥鱼音乐_7源_sidecar内置_修复版.zip` 之后的本轮工作副本。检验方式：CSS token 与规则静态解析 + 映射表统计 + WCAG 相对亮度计算 + jsdom 结构实跑；**未开窗截图、未实机目视**。

## 一、字体是否显示完全

### 1.1 一处确定问题（截图证据）

顶栏品牌区 `.sg-brand>div:last-child` 被锁死 `height:42px`，而听歌页原来是 `<h1>听歌</h1>`（浏览器默认 2em ≈ 32px + 上下 margin）叠加 `.sg-sub` 14px，两行远超 42px；`.sg-top` 无 `overflow:hidden`，于是副标题「在线播放器 · 由本机 WebView 输出音频」被挤到顶栏框外，形成截图里「下方字体在框外、框内只剩大字」的观感。

**本轮修复**：删掉 `<h1>听歌</h1>`；按 `style.css` 首行「由 theme.py + style.py 原样生成，勿手改」的纪律，**不手改生成产物**，改在最后加载的独立层 `icon-buttons.css` 覆盖 `.sg-brand>div:last-child{height:auto;min-height:42px}`，让文字区在框内自适应；副文本保留在 `.sg-top` 框内（DOM 区间核对通过）。下载页顶栏共用此规则，同样不再有锁高裁字风险。

### 1.2 4 材质 × 明暗：文本对比度（静态近似）

按 WCAG 相对亮度公式，把半透明 `--sg-fallback` 按 alpha 合成到 `--sg-bg` 作面板底；云母用 `--acrylic-fallback`、棱光用 `--mat-solid`；云母深色 `--sg-muted` 取材质覆盖值 `#C6D0DC`。

| 材质 | 分色 | 主文本 | 次文本 | 面板底（合成） | 主对比 | 次对比 | 判定 |
|---|---|---|---|---|---|---|---|
| 磨砂玻璃 | 浅 | `#111316` | `#2f353d` | `#F2F2F2` | 16.62 | 11.05 | 达标 |
| 磨砂玻璃 | 深 | `#e8ebee` | `#a8b0b8` | `#1D2124` | 13.55 | 7.39 | 达标 |
| 液态玻璃 | 浅 | `#111316` | `#2f353d` | `#F2F2F2` | 16.62 | 11.05 | 达标 |
| 液态玻璃 | 深 | `#e8ebee` | `#a8b0b8` | `#1D2124` | 13.55 | 7.39 | 达标 |
| 云母 MICA | 浅 | `#111316` | `#2f353d` | `#F6F9FC` | 17.61 | 11.71 | 达标 |
| 云母 MICA | 深 | `#e8ebee` | `#C6D0DC` | `#222C3A` | 11.78 | 9.04 | 达标 |
| 棱光 · Rimlit | 浅 | `#1B2029` | `#2f353d` | `#F4F6F9` | 15.09 | 11.43 | 达标 |
| 棱光 · Rimlit | 深 | `#e8ebee` | `#a8b0b8` | `#1D2124` | 13.55 | 7.39 | 达标 |

8 组主/次文本均高于 WCAG AA 4.5:1。**棱光深色实际使用 `--vib-label:#F2F6FC` 层级色**（本表用基础 `--sg-text` 近似），其亮度更高，方向上是更安全而非更危险。

### 1.3 其余 13 处 CSS 裁剪点（逐类判定）

| 类别 | 规则 | 判定 |
|---|---|---|
| 装饰容器固定高 + overflow | `.sg-logo` / `.sg-gear` / `.sg-progress` / `.sg-thumb` / `.pl-cover` / `.sg-sr` | 只含图片、进度填充或 sr-only 文本，**裁的是装饰不是字体** |
| 有意省略 + ellipsis | `.sg-cand-t` / `.sg-ball-bubble` / `.sg-fold-cur` / `.pl-row-title` / `.pl-row-sub` / `.pl-row-side` / `.sg-cand .sg-cand-artist` | 长歌名/摘要的**有意单行省略**，配套 `title` 或 tooltip 可补全；非"显示不全"缺陷 |
| 此前确定的 tooltip 裁剪 | `.sg-ico-btn::after` | 上一轮已改为 `<body>` 层 `position:fixed` 浮层，8 组下均不受祖先 `overflow:hidden` 影响 |

`.sg-ico-btn` 自身已 `overflow:visible`，覆盖 `.sg-btn{overflow:hidden}`；图标用 `currentColor` + `forced-colors` 降级，明暗两档都随主题换色。

## 二、是否有重复的图案（按钮）

按 `docs/icon-button-map.txt` 统计：**53 个图形按钮、34 个 symbol**（详情页代次；53/33、50/32、46/31 为历史统计）。逐组核对结论：

| 图标 | 复用 | 语义族 | 判定 |
|---|---|---|---|
| `refresh` | 4 | 重新试搜 / 刷新音乐库 / 刷新歌单 / 刷新播放状态 | 同为「重新取一次」，合理 |
| `trash` | 4 | 清空歌单 / 清空结果 / 清空队列 / 删除歌单 | 同为「删除」，合理 |
| `chevron-up` | 3 | 三个折叠区「收起」 | 同为折叠，`.is-folded` 翻转表示展开，合理 |
| `import` | 3 | 导入文件 / 导入 XSPF / 导入 M3U8 | 同为导入，合理 |
| `play` | 3 | 播放所选 / 播放歌单 / 播放 | 同为播放，合理 |
| `copy` `export` `list-plus` `pause` `search` `star` `star-off` `stop` | 各 2 | 复制 / 导出 / 加入 / 暂停 / 搜索 / 收藏 / 取消收藏 / 停止 | 成对动作语义一致，合理 |

**结论：没有「不同动作误用同一图案」的重复**。但查出一组**视觉近似冗余**：`ico-download`（箭头向下进托盘）与 `ico-import`（箭头向下进托盘）几何几乎相同，属于形状重复；在把 `btnBackDownload` 改为 `ico-back` 后该 symbol 已无引用，本轮删除。symbol 34 → **33**，全部静态 `use` 均已定义，唯一动态切换 `#ico-volume-off` 由 `player.js` 处理。

## 三、按钮图案设计是否符合逻辑

逐条核对 53 组映射，两处需要交代：

| 按钮 | 原图标 | 现图标 | 结论 |
|---|---|---|---|
| `btnBackDownload`「返回下载界面」 | `download`（向下箭头进托盘） | **`back`（左箭头）** | 原图标表示「执行下载」，与「返回上一界面」导航方向相反，属语义错配，**已修正** |
| ~~`plBtnSearchAndPlay`「用结果开播」~~ | ~~`player`（音符）~~ | — | 本轮按需求移除该机制与按钮；`ico-player` symbol 一并删除 |

其余：`check-all` 全部确认、`skip` 跳过、`clipboard-x` 复制失败清单、`link` 解析直链、`lyrics` 文本行、`sync` 媒体会话、`data` MPRIS、`shuffle` 交叉箭头、`volume`↔`volume-off` 动态切、`ball` 主题小球作主按钮、`gear` 设置、`check-circle` 检查音乐库、`pencil` 重命名、`plus` 新建、`list-minus` 移除 —— 图标与动作方向一致。

## 四、落地清单

1. 删 `<h1>听歌</h1>`，副文本留在 `.sg-top` 框内；`icon-buttons.css` 覆盖品牌区锁高（`style.css` 生成产物保持逐字节不变）。
2. `btnBackDownload` → `ico-back`，补回左箭头 symbol；删除无引用且与 `ico-import` 近似重复的 `ico-download`。
3. 映射表、图形按钮断言、ICON_BUTTONS.md 的 symbol 计数同步。

## 五、信息不足（不瞎编）

- 未开窗、未截图、未实机目视；**8 组下的真实渲染、backdrop-filter 合成、字体实际换行与缩放未验证**。对比度是静态 token 的 alpha 合成近似，叠自定义壁纸或 Vibrancy 混合后会有偏差。
- `ellipsis` 类规则是否有个别长文本被截得过多，需真机逐条看；已有 tooltip/title 兜底，不据静态规则判为缺陷。
- 图标「语义是否符合逻辑」是设计判断，未做用户识别度测试；依据为动作—图形方向的逐条核对，非可用性实验。
- 本轮未改 Rust 后端逻辑（除提速项，见 `本地播放器提速研究.md`），7 源 / 33 symbol / 70 命令等口径不变。
- 若回源仓重跑 `theme.py + style.py` 生成 `style.css`，只要生成规则仍锁 `height:42px`，本覆盖层依然生效（加载顺序在最后）；若把该覆盖误并入生成产物，重跑会被冲掉。
