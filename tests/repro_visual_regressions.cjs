/* 精准复现（修复前基线）：详情页紧凑态已移除 / 可视化歌词 / 桌面歌词首帧 / reduce 规则打架
   只读，不改产品文件。运行：node tests/repro_visual_regressions.cjs */
const fs = require('fs');
const path = require('path');
const root = path.resolve(__dirname, '..');
const rd = p => fs.readFileSync(path.join(root, p), 'utf8');
const html = rd('src/index.html');
const css = ['src/style.css', 'src/player.css', 'src/icon-buttons.css'].map(rd).join('\n');
const js = rd('src/player.js');
const out = [];
const ok = (name, cond, detail) => out.push([cond ? 'FIXED' : 'BUG', name, detail || '']);

// R1 详情页 + 紧凑视图：控制台被搬进详情页后，紧凑规则把整个 .pl-detail 隐藏
const compactHidesDetail = /#playerView\.is-compact[^{]*\.pl-detail[^{]*\{[^}]*display:none/.test(css);
const dockMovedIntoDetail = /host\.appendChild\(dock\)/.test(js) && /plDetailDockHost/.test(js);
const compactClosesDetail = /toggleCompactView[\s\S]{0,400}closeDetailPage/.test(js);
const compactEntryRemoved = !/toggleCompactView/.test(js) && !/id="plBtnMini"/.test(html) && !/is-compact/.test(css);
ok('R1 紧凑隐藏详情页→控制台消失（入口已整体移除）', (!compactHidesDetail || compactClosesDetail) && compactEntryRemoved,
   `compactHidesDetail=${compactHidesDetail} dockMovedIntoDetail=${dockMovedIntoDetail} compactEntryRemoved=${compactEntryRemoved}`);
const trapGuardsHidden = /trapDetailFocus[\s\S]{0,500}(page\.hidden|display\s*===\s*'none'|getComputedStyle)/.test(js);
ok('R1b 隐藏模态仍圈焦点→按钮无反应', trapGuardsHidden, `trapGuardsHidden=${trapGuardsHidden}`);

// R2 可视化歌词：容器 overflow:hidden，但高亮只滚 plLyrics/plDetailLyrics
const vizOverflowHidden = /\.sg-viz-lyrics\{[^}]*overflow:hidden/.test(css);
const vizScrollLogic = /--viz-shift/.test(js) && /\.sg-viz-track\{[^}]*translate3d/.test(css);
const noSivInViz = !/paintVisualizerLyrics[\s\S]{0,1800}\.scrollIntoView\s*\(/.test(js);
ok('R2 可视化歌词不滚动', !vizOverflowHidden || (vizScrollLogic && noSivInViz),
   `vizOverflowHidden=${vizOverflowHidden} vizScrollLogic=${vizScrollLogic} noSivInViz=${noSivInViz}`);
const guardedRebuild = /if \(sig !== vizLyricSig\) \{[\s\S]{0,200}track\.replaceChildren/.test(js);
const transitionOnTrack = /\.sg-viz-track\{[^}]*transition:transform/.test(css);
ok('R2b 每次高亮重建DOM→无过渡动态', guardedRebuild && transitionOnTrack,
   `guardedRebuild=${guardedRebuild} transitionOnTrack=${transitionOnTrack}`);

// R3 reduce 规则：player.css 想慢转，icon-buttons.css 用 !important 全杀
const playerKeepSpin = /pl-detail #plDetailCover\{animation:pl-vinyl-spin 24s linear infinite!important\}/.test(rd('src/player.css'));
const iconKillAll = /\.pl-detail-bg,\.pl-detail-cover,\.pl-detail \*\{animation:none!important/.test(rd('src/icon-buttons.css'));
const iconKillSpin = /html #playerView\.is-playing \.pl-detail \.pl-detail-cover #plDetailCover[\s\S]{0,120}animation:none!important/.test(rd('src/icon-buttons.css'));
ok('R3 reduce 两套规则互相打架', !(playerKeepSpin && (iconKillAll || iconKillSpin)),
   `playerKeepSpin=${playerKeepSpin} iconKillAll=${iconKillAll} iconKillSpin=${iconKillSpin}`);

// R4 桌面歌词：透明链依赖 JS module 执行后才加 class（首帧白底）
const headInline = /<head>[\s\S]*?<script(?![^>]*src)[^>]*>[\s\S]*?is-lyric-window[\s\S]*?<\/script>[\s\S]*?<\/head>/.test(html);
const lyricClassByJsOnly = /initDesktopLyricWindow[\s\S]{0,300}classList\.add\('is-lyric-window'\)/.test(js);
ok('R4 首帧透明不依赖module', headInline || !lyricClassByJsOnly,
   `headInline=${headInline} lyricClassByJsOnly=${lyricClassByJsOnly}`);
const lyricWhiteText = /\.sg-lyric-line\{[^}]*color:#fff|color:#fff[^}]*\.sg-lyric-line/.test(css) ||
  /\.sg-desktop-lyric\{[^}]*color:#fff/.test(css);
const lyricStroke = /\.sg-lyric-line[^{]*\{[^}]*-webkit-text-stroke/.test(css);
ok('R4b 白字在白底不可读→无描边兜底', !lyricWhiteText || lyricStroke,
   `lyricWhiteText=${lyricWhiteText} lyricStroke=${lyricStroke}`);
const dragDelegated = /document\.addEventListener\('pointerdown'[\s\S]{0,300}desktop_lyric_drag/.test(js);
const dragInvisibleError = /desktop_lyric_drag[\s\S]{0,200}(catch|setStatus|console)/.test(js);
ok('R4c 拖拽逐节点绑定+失败静默', dragDelegated || dragInvisibleError,
   `dragDelegated=${dragDelegated} dragInvisibleError=${dragInvisibleError}`);

for (const [s, n, d] of out) console.log(`${s.padEnd(5)} ${n} ${d}`);
console.log(`\n合计 BUG=${out.filter(x=>x[0]==='BUG').length} FIXED=${out.filter(x=>x[0]==='FIXED').length}`);
process.exitCode = 0;
