// 桌面形态行为级验证器：在 jsdom 里真实执行 src/player.js 的事件链，而不是只查源码字符串。
// 由 tests/test_desktop_behavior.py 调用；SG_PLAYER_JS 可指向变异副本做敏感性回归。
const { JSDOM } = require('jsdom');
const fs = require('fs');
const path = require('path');

const app = path.resolve(__dirname, '..');
const html = fs.readFileSync(path.join(app, 'src/index.html'), 'utf8');
const src = fs.readFileSync(process.env.SG_PLAYER_JS || path.join(app, 'src/player.js'), 'utf8');
const dom = new JSDOM(html, { runScripts: 'outside-only', url: 'http://localhost/' });
const w = dom.window;

const calls = [];
const listeners = {};
w.__calls__ = calls; w.__listeners__ = listeners;
w.__TAURI__ = {
  core: {
    invoke: async (c, a) => {
      calls.push({ command: c, args: a });
      if (c === 'mini_window_state') return { active: false, width: 1280, height: 800, x: 10, y: 20 };
      if (c === 'desktop_lyric_state') return false;
      if (c === 'stream_proxy') return { ok: true, base: 'http://127.0.0.1:9', token: 'tk', port: 9 };
      if (c === 'local_scan') return [{ id: 'local:x', path: '/tmp/x.mp3', fileName: 'x.mp3', title: 'X' }];
      return { ok: true, status: 'ok', command: c, message: '' };
    },
    convertFileSrc: p => 'asset://' + p
  },
  event: {
    listen: async (n, h) => { listeners[n] = h; return () => {}; },
    emit: async () => {}
  },
  dialog: { open: async () => null }
};

// 去掉尾部自启动两行（initPlayer 由 harness 显式调用，避免 DOMContentLoaded 时序不确定）
// 剥离尾部自启动块（harness 显式调 initPlayer）。兼容两代形态：
// 旧版 `if readyState...else initPlayer();`，新版 `const boot = ...; if...else boot();`
// 若不剥离，顶层会先跑一次 initPlayer，harness 再跑一次 → 双重绑定使快捷键/委托用例假红。
const cut = src
  .replace(/\/\/ 启动分流：[\s\S]*$/, '')
  .replace(/if \(document\.readyState === 'loading'\)[\s\S]*?else initPlayer\(\);/, '');

const harness = `
(async () => {
  const R = {}; const errs = [];
  try {
    localStorage.setItem('sg_local_dir', JSON.stringify('/tmp/music'));
    // jsdom 只装 player.js，没有 main.js 来切视图；显式打开播放器视图以复现真机前提。
    byId('playerView').hidden = false;
    initPlayer();
    R.init = true;
    R.b7_startup = __calls__.filter(c => ['mini_window_state','desktop_lyric_state','local_allow_dir','local_scan'].includes(c.command)).map(c => c.command);
    await new Promise(r => setTimeout(r, 200));
    R.b7_startup = __calls__.filter(c => ['mini_window_state','desktop_lyric_state','local_allow_dir','local_scan'].includes(c.command)).map(c => c.command);

    // B1 拖拽页判据单一事实源
    state.activeTab = 'queue';   R.b1_queue = isDragSortTab();
    state.activeTab = 'results'; R.b1_results = isDragSortTab();
    state.activeTab = 'playlists'; state.activePlaylistId = null; R.b1_playlists_root = isDragSortTab();
    state.activePlaylistId = 'p1'; R.b1_playlists_detail = isDragSortTab();

    // B2 queue 页 dragstart 必须真正设置 dragIdx
    state.activeTab = 'queue'; state.activePlaylistId = null;
    state.queue = [{id:'a',title:'A'},{id:'b',title:'B'},{id:'c',title:'C'}];
    state.currentIndex = 0;
    const list = byId('plList');
    const mkWrap = idx => {
      const d = document.createElement('div');
      d.className = 'pl-row-wrap'; d.dataset.dragIdx = String(idx);
      list.appendChild(d); return d;
    };
    const dt = { effectAllowed:'', dropEffect:'', setData(){} };
    const fire = (type, el) => {
      const ev = new Event(type, {bubbles:true, cancelable:true});
      Object.defineProperty(ev, 'dataTransfer', {value: dt});
      el.dispatchEvent(ev); return ev;
    };
    const src0 = mkWrap(0), dst2 = mkWrap(2);
    fire('dragstart', src0);
    R.b2_dragIdx = state.dragIdx;

    // B3 drop 必须发出 queue_reorder 且 order 为 0 移到 2 的结果
    __calls__.length = 0;
    fire('drop', dst2);
    await new Promise(r => setTimeout(r, 60));
    const ro = __calls__.filter(c => c.command === 'queue_reorder');
    R.b3_calls = ro.length;
    R.b3_order = ro.length ? ro[0].args.order : null;
    R.b3_queue = state.queue.map(t => t.id);

    // B4 拖到列表末尾外（to=-1）必须被拒，不产生 reorder、队列不变
    // 注意：B3 成功后 renderAll() 会 replaceChildren 清空 #plList，必须重新挂节点才能冒泡。
    __calls__.length = 0;
    const before = state.queue.map(t => t.id);
    const src4 = mkWrap(0);
    fire('dragstart', src4);
    const outside = document.createElement('div');
    outside.className = 'pl-outside'; list.appendChild(outside);
    fire('drop', outside);
    await new Promise(r => setTimeout(r, 60));
    R.b4_reorder = __calls__.filter(c => c.command === 'queue_reorder').length;
    R.b4_unchanged = JSON.stringify(before) === JSON.stringify(state.queue.map(t => t.id));

    // B5 Rust emit_to("main") 的窗口态回写必须同步 state 与 aria-pressed
    const btn = byId('plBtnDesktopLyric');
    if (__listeners__['sg-desktop-lyric-state']) {
      __listeners__['sg-desktop-lyric-state']({ payload: true });
      R.b5_on = { state: state.desktopLyric, aria: btn && btn.getAttribute('aria-pressed') };
      __listeners__['sg-desktop-lyric-state']({ payload: false });
      R.b5_off = { state: state.desktopLyric, aria: btn && btn.getAttribute('aria-pressed') };
    } else R.b5_on = null;

    // B6 gapless 预热节点：CORS 属性在 src 之前设置
    state.prefetchAudioEl = null; state.prefetchFor = '';
    try { Object.defineProperty(audio, 'duration', {configurable:true, value: 20}); audio.currentTime = 15; } catch(e) { errs.push('audio duration: '+e); }
    state.streamBase = 'http://127.0.0.1:9'; state.streamToken = 'tk';
    state.queue = [{id:'a',title:'A'},{id:'b',title:'B'}];
    state.currentIndex = 0;
    state.resolved = new Map([['b', { url:'http://cdn/x.mp3', ok:true }]]);
    __calls__.length = 0;
    try { await maybePrefetchNext(); } catch (e) { errs.push('maybePrefetchNext: ' + e); }
    R.b6_prefetchCross = state.prefetchAudioEl ? state.prefetchAudioEl.crossOrigin : null;
    R.b6_hasSrc = state.prefetchAudioEl ? Boolean(state.prefetchAudioEl.getAttribute('src')) : false;

    // B7 已在 initPlayer() 后立即取样（避免后续 __calls__.length=0 清掉启动调用）

    R.listeners = Object.keys(__listeners__);

    // ---- D 组：详情页歌词滚动 / 退出复位 / 搜索可达 ----
    // 桩：scrollIntoView 若被调用即计数（修复后应为 0）。
    let sivCalls = 0;
    Element.prototype.scrollIntoView = function () { sivCalls += 1; };
    const lines = [{t:0,text:'A'},{t:5,text:'B'},{t:10,text:'C'}];
    const dl = byId('plDetailLyrics'), side = document.querySelector('.sg-pl-side');
    paintLyrics(dl, lines, '');
    Object.defineProperty(dl, 'scrollHeight', {configurable:true, value:1000});
    Object.defineProperty(dl, 'clientHeight', {configurable:true, value:200});
    // 让激活行与容器返回不同的矩形，确保滚动计算真的走差值路径
    const spans = dl.querySelectorAll('.pl-lyric-line');
    spans[2].getBoundingClientRect = () => ({top:400, height:20, bottom:420, left:0, right:0, width:0});
    dl.getBoundingClientRect = () => ({top:100, height:200, bottom:300, left:0, right:0, width:0});
    state.lyricLines = lines; state.lyricIdx = -1;
    side.scrollTop = 137; document.body.scrollTop = 88;
    openDetailPage(byId('plBtnOpenDetail'));
    updateLyricHighlight(12);
    R.d1_siv = sivCalls;                    // 期望 0：不调用 scrollIntoView
    R.d2_side = side.scrollTop;             // 期望 137：底层侧栏不被带动
    R.d2_body = document.body.scrollTop;    // 期望 88：body 不被带动
    R.d3_box = dl.scrollTop;                // 期望 >0：只作用于详情页歌词容器
    R.d3_on = dl.querySelectorAll('.pl-lyric-line.on').length;
    closeDetailPage();
    R.d4_side = side.scrollTop;             // 期望 0：退出回到最上方
    R.d4_body = document.body.scrollTop;
    R.d4_box = dl.scrollTop;
    R.d4_class = document.body.classList.contains('pl-detail-active');
    const q = byId('plQuery');
    R.d5_search = { inert: q.hasAttribute('inert'), disabled: q.disabled,
                    connected: q.isConnected, hidden: q.hidden,
                    focusable: (q.focus(), document.activeElement === q) };
    // ---- E 组：应用内快捷键真实派发 ----
    const sleep = ms => new Promise(r => setTimeout(r, ms));
    const fireKey = (code, opts = {}) => {
      const ev = new KeyboardEvent('keydown', Object.assign({bubbles:true, cancelable:true, code: code, key: code}, opts));
      (opts.target || document).dispatchEvent(ev); return ev;
    };
    const nCalls = cmd => __calls__.filter(c => c.command === cmd).length;
    // 焦点先离开输入框（D5 曾聚焦 plQuery），否则 Slash 用例会假绿。
    byId('plBtnStop').focus();
    __calls__.length = 0;
    const eS = fireKey('KeyS'); await sleep(40);
    R.e1_stop = nCalls('player_stop'); R.e1_prevented = eS.defaultPrevented;
    __calls__.length = 0;
    fireKey('KeyH'); await sleep(40); R.e2_shuffle = nCalls('player_set_shuffle');
    __calls__.length = 0;
    fireKey('KeyR'); await sleep(40); R.e3_repeat = nCalls('player_set_repeat');
    __calls__.length = 0;
    fireKey('BracketRight'); await sleep(40); R.e4_rate = nCalls('player_set_rate');
    __calls__.length = 0;
    fireKey('Digit3'); await sleep(60); R.e5_tab = state.activeTab;
    const q3 = byId('plQuery');
    fireKey('Slash'); R.e6_focus = document.activeElement === q3;
    __calls__.length = 0;
    fireKey('KeyC'); await sleep(20); R.e7_dock = {collapsed: state.dockCollapsed,
      aria: byId('plBtnDockToggle').getAttribute('aria-expanded')};
    // 守卫：输入框焦点 / 修饰键组合都不得触发
    __calls__.length = 0;
    fireKey('KeyS', {target: q3}); await sleep(30); R.e8_input = nCalls('player_stop');
    fireKey('KeyS', {ctrlKey: true}); await sleep(30); R.e8_ctrl = nCalls('player_stop');
    fireKey('KeyS', {shiftKey: true}); await sleep(30); R.e8_shift = nCalls('player_stop');
    // 提示属性（可发现性）
    R.e9_hints = {
      stop: byId('plBtnStop').getAttribute('aria-keyshortcuts'),
      stopTip: byId('plBtnStop').dataset.shortcut,
      play: byId('plBtnPlay').getAttribute('aria-keyshortcuts'),
      query: byId('plQuery').getAttribute('aria-keyshortcuts')
    };
    // 全局快捷键 action 扩展
    handleGlobalShortcut('favorite'); await sleep(30);
    R.e10_globalFavorite = Boolean(state.favoriteIds);

    // ---- F 组：本轮截图问题回归 ----
    // F1 音源 chip 选中态（class + aria-pressed 与蓝色泛光样式分离验证）
    buildSourceChips();
    const chips = Array.from(byId('plSourceChips').querySelectorAll('.pl-source'));
    R.f1_total = chips.length;
    const c0 = chips[0];
    R.f1_initial = {on: c0.classList.contains('on'), aria: c0.getAttribute('aria-pressed')};
    c0.click(); R.f1_off = {on: c0.classList.contains('on'), aria: c0.getAttribute('aria-pressed')};
    c0.click(); R.f1_on = {on: c0.classList.contains('on'), aria: c0.getAttribute('aria-pressed')};

    // F2 侧栏码率：曲目自带位优先，解析结果兜底
    state.queue = [{id:'f2', title:'F2', artist:'A', bitrate:1114, source:'qq'}];
    state.currentIndex = 0;
    renderAll();
    R.f2_track = byId('plNowBitrate').textContent;
    updateAudioMeta({ext:'mp3', bitrate:320, duration:200});
    R.f2_resolved = byId('plNowBitrate').textContent;
    updateAudioMeta(null);
    R.f2_reset = byId('plNowBitrate').textContent;
    R.f2_detail = byId('plMetaBitrate') ? byId('plMetaBitrate').textContent : null;

    // F3 页面内精简布局已整体移除：无按钮、无 state、无 CSS 类，详情页仍可正常开合
    R.f3_no_compact = (!byId('plBtnMini') && !('compact' in state)
                       && !byId('playerView').classList.contains('is-compact')
                       && typeof toggleCompactView === 'undefined');
    openDetailPage(); closeDetailPage();
    R.f3_detail_reopen = !state.detailOpen && byId('playerView').contains(byId('plDock'));

    // F4 迷你窗口命令失败：可见错误提示 + 状态/浮层不变
    const origInvoke = window.__TAURI__.core.invoke;
    window.__TAURI__.core.invoke = async (c, a) => {
      __calls__.push({command:c, args:a});
      if (c === 'mini_window_enter') throw new Error('模拟窗口命令失败');
      return {ok:true, status:'ok', command:c, message:''};
    };
    await toggleAppleMini(true);
    R.f4_state = state.appleMini;
    R.f4_overlay = byId('sgMiniOverlay').hidden;
    R.f4_output = (byId('plOutputState') || {}).textContent;
    R.f4_status = (byId('plStatus') || {}).textContent;
    window.__TAURI__.core.invoke = origInvoke;

    // ---- G 组：本轮详情页控制台 / combobox / 可视化 / 歌词窗口 ----
    closeDetailPage();
    byId('playerView').hidden = false;
    // G1 详情页展开控制台后，选项按钮真实派发命令（实证「点击无反应」已修）
    openDetailPage(byId('plBtnOpenDetail'));
    setDetailDockOpen(true);
    __calls__.length = 0;
    const gRate = document.querySelector('#plDock .pl-rate[data-rate="1.5"]');
    const gRep = document.querySelector('#plDock .pl-repeat[data-repeat="track"]');
    if (gRate) gRate.click();
    if (gRep) gRep.click();
    await sleep(60);
    R.g1_commands = __calls__.filter(c => ['player_set_rate','player_set_repeat'].includes(c.command)).map(c => c.command);
    R.g1_dockParent = byId('plDock').parentNode.id;
    closeDetailPage();

    // G2 APG combobox 展开 → 选中 → 派发 change → 落到既有逻辑
    const cbBtn = byId('plEqPreset'), cbList = byId('plEqPresetList');
    cbBtn.click();
    R.g2_open = {expanded: cbBtn.getAttribute('aria-expanded'), hidden: cbList.hidden};
    __calls__.length = 0;
    const opt = cbList.querySelector('[data-value="jazz"]');
    if (opt) opt.click();
    R.g2_value = cbBtn.dataset.value;
    R.g2_label = cbBtn.querySelector('.sg-combobox-value').textContent;
    R.g2_closed = cbBtn.getAttribute('aria-expanded');
    R.g2_selected = cbList.querySelector('[aria-selected="true"]').dataset.value;
    // 音效预设应用不产生新命令（只改 AudioContext 节点），此处验证无异常
    R.g2_calls = __calls__.map(c => c.command);

    // G3 音乐可视化：常态→图6→退出
    toggleVisualizer(true);
    R.g3_open = {hidden: byId('sgVisualizer').hidden, pressed: byId('plBtnSpectrum').getAttribute('aria-pressed'),
      body: document.body.classList.contains('sg-viz-active')};
    state.lyricLines = [{t:0,text:'第一行'},{t:10,text:'第二行'}];
    state.lyricIdx = 1;
    paintVisualizerLyrics();
    R.g3_lines = byId('sgVizLyrics').querySelectorAll('.sg-viz-line').length;
    R.g3_on = byId('sgVizLyrics').querySelector('.sg-viz-line.on').textContent;
    setPlayStateVisual('playing');
    R.g3_playing = byId('sgVisualizer').classList.contains('is-playing');
    setPlayStateVisual('paused');
    R.g3_paused = !byId('sgVisualizer').classList.contains('is-playing');
    toggleVisualizer(false);
    R.g3_close = byId('sgVisualizer').hidden;

    // G4 桌面歌词按行推送（主窗口视角）
    state.desktopLyric = true;
    state.lyricLines = [{t:0,text:'A 行'},{t:5,text:'B 行'}];
    state.lyricIdx = 1;
    __calls__.length = 0;
    pushDesktopLyrics();
    R.g4_sync = __calls__.filter(c => c.command === 'desktop_lyric_sync').map(c => ({text:c.args.text, index:c.args.index}));
    state.desktopLyric = false;

    // G5 窗口标记识别（注入标记优先于 hash）
    window.__SG_DESKTOP_LYRIC__ = true;
    R.g5_ident = isDesktopLyricWindow();
    delete window.__SG_DESKTOP_LYRIC__;
    R.g5_hashOnly = isDesktopLyricWindow();

  } catch (e) { errs.push(String((e && e.stack) || e)); }
  R.errs = errs;
  window.__RESULT__ = JSON.stringify(R);
})();`;

w.eval(cut + '\n' + harness);
setTimeout(() => {
  console.log('RESULT:' + (w.__RESULT__ || '{}'));
  process.exit(0);
}, 2000);
