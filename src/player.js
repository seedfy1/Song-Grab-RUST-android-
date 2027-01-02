// 听歌界面：浏览器音频负责真正出声，Rust 音乐库负责队列、收藏、歌单与持久化。
const SOURCE_LABELS = {
  bilibili: 'B站', netease: '网易', qq: 'QQ', kugou: '酷狗', kuwo: '酷我', migu: '咪咕',
  joox: 'JOOX'
};
const SOURCE_KEYS = ['bilibili', 'netease', 'qq', 'kugou', 'kuwo', 'migu', 'joox'];
const REPEAT_LABELS = { none: '不循环', track: '单曲循环', playlist: '列表循环' };
const THUMB_NOTE_SVG = '<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path fill="currentColor" d="M12 3v10.55A4 4 0 1 0 14 17V7h4V3h-6z"/></svg>';

const state = {
  queue: [],
  currentIndex: -1,
  results: [],
  favorites: [],
  favoriteIds: new Set(),
  playlists: [],
  activeTab: 'results',
  activePlaylistId: null,
  sourceEnabled: Object.fromEntries(SOURCE_KEYS.map(k => [k, true])),
  repeatMode: 'none',
  shuffle: false,
  volume: 1,
  muted: false,
  lastVolume: 1,
  rate: 1,
  phase: 'idle',
  loadToken: 0,
  searchToken: 0,
  resolved: new Map(),
  lastExport: '',
  seeking: false,
  syncTimer: 0,
  progressSyncAt: 0,
  backendPositionUs: 0,
  hasLoadedLibrary: false,
  streamBase: '',
  streamToken: '',
  coverUrl: '',
  coverToken: 0,
  lyricsToken: 0,
  lyricsFor: '',
  folders: [],
  activeFolderId: null,
  playlistCoverDraft: '',
  folderCoverDraft: '',
  collectionDialog: null,
  dockCollapsed: false,
  pressTimer: 0,
  suppressFavClick: false,
  pickMenu: null,
  detailOpen: false,
  detailDockOpen: false,
  detailTrigger: null,
  dockHome: null,
  dockNext: null,
  lyricRaw: '',
  lyricLines: [],
  lyricIdx: -1,
  eqPreset: 'flat',
  eqNodes: null,
  audioCtx: null,
  analyser: null,
  spectrumRaf: 0,
  visualizer: false,
  vizRaf: 0,
  sleepUntil: 0,
  sleepAtEnd: false,
  appleMini: false,
  desktopLyric: false,
  localTracks: [],
  localDir: '',
  gaplessReadyFor: '',
  recent: [],
  playStats: { plays: 0, ms: 0 },
  prefetchAudioEl: null,
  prefetchFor: ''
};

let audio = null;
function nativeAudioActive() {
  return Boolean(window.NativeAudio && window.NativeAudio.isNative);
}
const byId = id => document.getElementById(id);

let streamProxyPromise = null;

// 只查一次装配态：未启动代理时如实退回原直链，不伪造可用 URL。
async function ensureStreamProxy() {
  if (!streamProxyPromise) {
    streamProxyPromise = rawInvoke('stream_proxy').then(r => {
      const v = r && r.ok && r.value;
      if (v && v.ok && v.base && v.token) {
        state.streamBase = v.base; state.streamToken = v.token;
      } else {
        state.streamBase = ''; state.streamToken = '';
      }
      return state.streamBase;
    }).catch(() => { state.streamBase = ''; state.streamToken = ''; return ''; });
  }
  return streamProxyPromise;
}

// Referer 是 forbidden request header，前端无法设置；改由本地回环代理注入后转发 Range。
function toPlayableUrl(url) {
  if (!state.streamBase || !state.streamToken) return url;
  return state.streamBase + '/' + state.streamToken + '?u=' + encodeURIComponent(url);
}

// B站搜索接口返回的封面是协议相对地址（//i0.hdslb.com/...），必须补 https 才能给 WebView 加载。
function normalizeCoverUrl(value) {
  const raw = String(value == null ? '' : value).trim();
  if (/^https?:\/\//i.test(raw)) return raw;
  if (/^\/\/[^\s/]+/.test(raw)) return 'https:' + raw;
  return '';
}

function playableCoverUrl(value) {
  const url = normalizeCoverUrl(value);
  return url ? toPlayableUrl(url) : '';
}

async function rawInvoke(cmd, args = {}) {
  try {
    if (!(window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke)) {
      return { ok: false, error: '桌面命令桥不可用' };
    }
    const value = await window.__TAURI__.core.invoke(cmd, args);
    return { ok: true, value };
  } catch (err) {
    let detail = err && err.message ? err.message : (typeof err === 'string' ? err : String(err || '未知错误'));
    if (detail === '未知错误') detail = '命令未返回可用结果';
    return { ok: false, error: detail };
  }
}

function setStatus(text) {
  const el = byId('plStatus');
  if (el) el.textContent = String(text == null ? '' : text);
}

function setOutput(text, kind = '') {
  const el = byId('plOutputState');
  if (!el) return;
  el.textContent = String(text == null ? '' : text);
  el.classList.toggle('is-playing', kind === 'playing');
  el.classList.toggle('is-error', kind === 'error');
  el.classList.toggle('is-busy', kind === 'busy');
  el.title = el.textContent;
}

function fmtTime(seconds) {
  const n = Number(seconds);
  if (!Number.isFinite(n) || n <= 0) return '0:00';
  const whole = Math.floor(n);
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = String(whole % 60).padStart(2, '0');
  return h > 0 ? h + ':' + String(m).padStart(2, '0') + ':' + s : m + ':' + s;
}

function fmtDate(value) {
  if (!value) return '未知时间';
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return String(value);
  const p = n => String(n).padStart(2, '0');
  return d.getFullYear() + '-' + p(d.getMonth() + 1) + '-' + p(d.getDate()) + ' ' + p(d.getHours()) + ':' + p(d.getMinutes());
}

function trackFromSong(song) {
  const src = song.source || {};
  return {
    id: String(song.id || ''),
    title: String(song.name || song.title || ''),
    artist: String(song.artist || ''),
    album: String(song.album || ''),
    duration: Number(song.duration) > 0 ? Number(song.duration) : 0,
    cover: normalizeCoverUrl(song.cover),
    bitrate: Number(song.bitrate) > 0 ? Number(song.bitrate) : 0,
    source: String(src.platform || ''),
    sourceId: String(src.source_id || src.sourceId || ''),
    url: ''
  };
}

function normalizeTrack(t) {
  return {
    id: String(t.id || ''), title: String(t.title || ''), artist: String(t.artist || ''), album: String(t.album || ''),
    duration: Number(t.duration) > 0 ? Number(t.duration) : 0, cover: normalizeCoverUrl(t.cover),
    bitrate: Number(t.bitrate) > 0 ? Number(t.bitrate) : 0,
    source: String(t.source || ''), sourceId: String(t.sourceId || t.source_id || ''), url: String(t.url || '')
  };
}

function displayTrack(t) {
  return [t.title || '（无标题）', t.artist ? ' — ' + t.artist : ''].join('');
}

function currentTrack() {
  return state.currentIndex >= 0 && state.currentIndex < state.queue.length ? state.queue[state.currentIndex] : null;
}

function mediaErrorText(err) {
  const map = { 1: '播放被中止', 2: '读取音频时发生网络错误', 3: '音频解码失败', 4: '当前格式或地址无法播放' };
  return (err && map[err.code]) || (err && err.message) || '音频输出失败';
}

function setPlayStateVisual(phase) {
  const playing = phase === 'playing';
  const btn = byId('plBtnPlay');
  if (btn) {
    btn.dataset.state = playing ? 'playing' : 'paused';
    btn.setAttribute('aria-pressed', playing ? 'true' : 'false');
    setIcoLabel(btn, playing ? '暂停' : '播放');
  }
  const miniPlay = byId('dlMiniPlay');
  if (miniPlay) miniPlay.textContent = playing ? '暂停' : '播放';
  const pv = byId('playerView');
  if (pv) pv.classList.toggle('is-playing', playing);
  const detail = byId('plDetailPage');
  if (detail) detail.classList.toggle('is-playing', playing);
  const viz = byId('sgVisualizer');
  if (viz) viz.classList.toggle('is-playing', playing);
  const el = byId('plPlayState');
  if (!el) return;
  const info = {
    resolving: ['正在解析', ''], loading: ['正在连接音频', ''], playing: ['正在播放', 'is-playing'],
    paused: ['已暂停', ''], error: ['播放受阻', 'is-error'], ended: ['播放结束', ''], idle: ['已停止', '']
  }[phase] || ['已停止', ''];
  el.textContent = info[0];
  el.className = 'pl-state ' + info[1];
}

function updateQueueMeta() {
  const el = byId('plQueueMeta');
  if (!el) return;
  if (!state.queue.length) { el.textContent = '队列为空'; return; }
  const cur = currentTrack();
  el.textContent = '共 ' + state.queue.length + ' 首' + (cur ? ' · 当前第 ' + (state.currentIndex + 1) + ' 首' : ' · 尚未开始');
}

function updateRateUI() {
  const val = byId('plRateVal');
  if (val) val.textContent = '当前倍速 ' + state.rate + '×';
  document.querySelectorAll('#playerView .pl-rate').forEach(btn => {
    const on = Number(btn.dataset.rate) === state.rate;
    btn.classList.toggle('on', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
  });
}

// 图形按钮的动态文字：写入 sr-only 文本 + aria-label/title/data-tip，不覆盖 <svg> 图标。
function setIcoLabel(el, text) {
  if (!el) return;
  const lab = el.querySelector('.sg-sr');
  if (lab) lab.textContent = text;
  el.setAttribute('aria-label', text);
  el.removeAttribute('title'); // 由 body 层 tooltip 接管，避免原生提示双份出现
  el.dataset.tip = text;
}

function parseLrcLines(raw) {
  const rows = [];
  for (const line of String(raw || '').replace(/\r\n?/g, '\n').split('\n')) {
    const m = /^\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\](.*)$/.exec(line.trim());
    if (!m) continue;
    const frac = m[3] ? Number(m[3]) / Math.pow(10, m[3].length) : 0;
    const body = m[4].replace(/\[\d{1,3}:\d{2}(?:[.:]\d{1,3})?\]/g, '').trim();
    if (body) rows.push({ t: Number(m[1]) * 60 + Number(m[2]) + frac, text: body });
  }
  return rows.sort((x, y) => x.t - y.t);
}

function paintLyrics(container, lines, plain) {
  if (!container) return;
  container.textContent = '';
  if (!lines.length) { container.textContent = plain; return; }
  const frag = document.createDocumentFragment();
  lines.forEach((line, i) => {
    const span = document.createElement('span');
    span.className = 'pl-lyric-line';
    span.dataset.line = String(i);
    span.textContent = line.text;
    frag.appendChild(span);
  });
  container.appendChild(frag);
}

function updateLyricHighlight(pos) {
  const lines = state.lyricLines;
  if (!lines.length) return;
  let idx = -1;
  for (let i = 0; i < lines.length; i++) { if (lines[i].t <= pos) idx = i; else break; }
  if (idx === state.lyricIdx) return;
  state.lyricIdx = idx;
  pushDesktopLyrics();
  paintVisualizerLyrics();
  // 两处高亮 class 都要同步；但「自动滚动」只作用于当前真正可见的那个容器。
  // 绝不用 Element.scrollIntoView：它会连带滚动整条祖先链（底层 .sg-pl-side 与
  // body 都是 overflow:hidden 的可滚动容器），详情页开着时把底层主界面/控制台一起
  // 卷走，退出后页面停在中间、顶部搜索框滚出视野。改为只写目标容器自身的 scrollTop。
  const scrollId = state.detailOpen ? 'plDetailLyrics' : 'plLyrics';
  for (const id of ['plLyrics', 'plDetailLyrics']) {
    const box = byId(id); if (!box) continue;
    box.querySelectorAll('.pl-lyric-line').forEach(el => el.classList.toggle('on', Number(el.dataset.line) === idx));
    if (id !== scrollId || box.scrollHeight <= box.clientHeight) continue;
    const active = idx >= 0 ? box.querySelector('.pl-lyric-line.on') : null;
    if (!active) continue;
    const r = active.getBoundingClientRect(), b = box.getBoundingClientRect();
    // 只改自身 scrollTop，浏览器自动钳位到 [0, scrollHeight-clientHeight]，不触碰任何祖先。
    box.scrollTop += (r.top + r.height / 2) - (b.top + b.height / 2);
  }
}

/** 把可能被详情页/歌词高亮带偏的主视图滚动位置归零，保证退出后回到最上方。 */
function resetMainScrollTop() {
  const nodes = [document.scrollingElement, document.body, byId('playerView'),
    document.querySelector('.sg-pl-side'), byId('plList'), byId('plDetailLyrics')];
  for (const el of nodes) {
    if (!el) continue;
    try { if (el.scrollTop) el.scrollTop = 0; } catch (_) { /* 非滚动容器忽略 */ }
  }
}

/** 歌词同时写入「正在播放」侧栏与详情页；两处口径永远一致，不做二次解析。 */
function setLyricsText(text) {
  const value = String(text == null ? '' : text);
  const a = byId('plLyrics'), b = byId('plDetailLyrics');
  state.lyricLines = parseLrcLines(state.lyricRaw);
  state.lyricIdx = -1;
  paintLyrics(a, state.lyricLines, value);
  paintLyrics(b, state.lyricLines, value);
  pushDesktopLyrics();
}

function updateVolumeUI() {
  const s = byId('plVolume');
  const val = byId('plVolumeVal');
  const mute = byId('plBtnMute');
  const level = Math.round(state.volume * 100);
  if (s) s.value = String(level);
  if (val) val.textContent = (state.muted ? 0 : level) + '%';
  if (mute) {
    setIcoLabel(mute, state.muted ? '取消静音' : '静音');
    mute.setAttribute('aria-pressed', state.muted ? 'true' : 'false');
    const use = mute.querySelector('use');
    if (use) use.setAttribute('href', state.muted ? '#ico-volume-off' : '#ico-volume');
  }
}

function updateRepeatUI() {
  document.querySelectorAll('#playerView .pl-repeat').forEach(btn => {
    const on = btn.dataset.repeat === state.repeatMode;
    btn.classList.toggle('on', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
  });
  const sh = byId('plBtnShuffle');
  if (sh) { setIcoLabel(sh, '随机：' + (state.shuffle ? '开' : '关')); sh.setAttribute('aria-pressed', state.shuffle ? 'true' : 'false'); sh.classList.toggle('on', state.shuffle); }
}

function updateFavState() {
  const el = byId('plFavState');
  const cur = currentTrack();
  if (el) el.textContent = '当前歌曲收藏状态：' + (!cur ? '无正在播放的歌曲' : (state.favoriteIds.has(cur.id) ? '已收藏' : '未收藏'));
  // 心形是单一 toggle：空心=未收藏，红色实心=已收藏；两个位置的按钮同步。
  const btn = byId('plBtnFavToggle');
  if (btn) {
    const on = !!cur && state.favoriteIds.has(cur.id);
    btn.classList.toggle('is-fav', on);
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
    setIcoLabel(btn, on ? '取消收藏当前' : '收藏当前');
  }
  document.querySelectorAll('.pl-row-fav, #plBtnFavToggle').forEach(b => {
    if (b.id === 'plBtnFavToggle') return;
    const on = state.favoriteIds.has(b.dataset.id || '');
    b.classList.toggle('is-fav', on);
    b.setAttribute('aria-pressed', on ? 'true' : 'false');
    setIcoLabel(b, on ? '取消收藏：' + (b.dataset.name || '这首歌') : '收藏：' + (b.dataset.name || '这首歌'));
  });
}

let favHasToken = 0;
async function verifyFavoriteHas() {
  const t = currentTrack();
  const token = ++favHasToken;
  if (!t) return;
  const r = await rawInvoke('favorite_has', { id: t.id });
  if (!r.ok || token !== favHasToken) return;
  const cur = currentTrack();
  if (!cur || cur.id !== t.id) return;
  const has = r.value === true;
  if (state.favoriteIds.has(t.id) !== has) {
    if (has) state.favoriteIds.add(t.id); else state.favoriteIds.delete(t.id);
    updateFavState();
  }
}

function currentListTracks() {
  switch (state.activeTab) {
    case 'queue': return state.queue;
    case 'favorites': return state.favorites.map(f => normalizeTrack(f.track || f));
    case 'results': return state.results;
    case 'recent': return state.recent.map(normalizeTrack);
    case 'local': return state.localTracks.map(normalizeTrack);
    case 'playlists': {
      const p = state.playlists.find(x => x.id === state.activePlaylistId);
      return p ? (p.tracks || []).map(normalizeTrack) : [];
    }
    default: return [];
  }
}

function updateCurrentInfo() {
  const t = currentTrack();
  const label = byId('plSelectedLabel');
  if (label) label.textContent = t ? (t.title || '（无标题）') : '尚未播放';
  const meta = byId('plSelectedMeta');
  if (meta) meta.textContent = t
    ? [t.artist || '未知歌手', t.album || ''].filter(Boolean).join(' · ')
    : '点曲目右侧三角形即可播放。';
  syncCurrentCover(t);
  updateFavState();
  syncVisualizerMeta();
  paintVisualizerLyrics();
  void verifyFavoriteHas();
}

function makeThumb(track) {
  const box = document.createElement('span');
  box.className = 'sg-thumb pl-row-thumb';
  box.setAttribute('aria-hidden', 'true');
  box.innerHTML = THUMB_NOTE_SVG;
  const src = playableCoverUrl(track.cover);
  if (!src) return box;
  const img = document.createElement('img');
  img.alt = '';
  img.loading = 'lazy';
  img.decoding = 'async';
  img.draggable = false;
  img.addEventListener('load', () => img.classList.add('is-loaded'), { once: true });
  img.addEventListener('error', () => img.classList.remove('is-loaded'), { once: true });
  img.src = src;
  if (img.complete && img.naturalWidth > 0) img.classList.add('is-loaded');
  box.appendChild(img);
  return box;
}

function makeRow(track, index) {
  const wrap = document.createElement('div');
  wrap.className = 'pl-row-wrap';
  wrap.setAttribute('role', 'listitem');
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'pl-row';
  btn.dataset.id = track.id;
  const cur = currentTrack();
  if (cur && cur.id === track.id && state.phase !== 'idle') btn.classList.add('is-current');

  const main = document.createElement('span'); main.className = 'pl-row-main';
  const title = document.createElement('span'); title.className = 'pl-row-title'; title.textContent = track.title || '（无标题）';
  const sub = document.createElement('span'); sub.className = 'pl-row-sub';
  sub.textContent = [track.artist || '未知歌手', track.album || ''].filter(Boolean).join(' · ');
  main.appendChild(title); main.appendChild(sub);
  const side = document.createElement('span'); side.className = 'pl-row-side';
  side.textContent = [SOURCE_LABELS[track.source] || track.source || '未知来源',
                      Number(track.bitrate) > 0 ? Number(track.bitrate) + ' kbps' : '码率未知'].join(' · ');
  const time = document.createElement('span'); time.className = 'pl-row-time'; time.textContent = fmtTime(track.duration);
  btn.appendChild(makeThumb(track)); btn.appendChild(main); btn.appendChild(side); btn.appendChild(time);
  btn.title = displayTrack(track) + ' · 点右侧三角形播放';

  const play = document.createElement('button');
  play.type = 'button';
  play.className = 'sg-btn sg-btn-sm sg-icon-btn pl-row-play';
  const label = '直接播放：' + displayTrack(track);
  play.setAttribute('aria-label', label);
  play.title = label;
  play.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path fill="currentColor" d="M8 5v14l11-7z"/></svg>';

  const mkIco = (cls, icon, text) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'sg-btn sg-btn-sm sg-ico-btn ' + cls;
    b.dataset.id = track.id;
    b.dataset.name = displayTrack(track);
    b.dataset.tip = text;
    b.setAttribute('aria-label', text);
    b.innerHTML = '<svg class="sg-ico" aria-hidden="true" focusable="false"><use href="#ico-' + icon + '"></use></svg><span class="sg-sr">' + text + '</span>';
    return b;
  };
  const fav = mkIco('pl-row-fav', 'heart', (state.favoriteIds.has(track.id) ? '取消收藏：' : '收藏：') + displayTrack(track));
  fav.setAttribute('aria-pressed', state.favoriteIds.has(track.id) ? 'true' : 'false');
  if (state.favoriteIds.has(track.id)) fav.classList.add('is-fav');
  const dl = mkIco('pl-row-dl', 'row-save', '下载：' + displayTrack(track));
  const add = mkIco('pl-row-add', 'collection-add', '加入歌单：' + displayTrack(track));
  const actions = document.createElement('span');
  actions.className = 'pl-row-actions';
  if (state.activeTab === 'local') actions.appendChild(mkIco('pl-row-local-tag', 'pencil', '编辑标签：' + displayTrack(track)));
  actions.appendChild(dl); actions.appendChild(add); actions.appendChild(fav); actions.appendChild(play);
  wrap.appendChild(btn);
  wrap.appendChild(actions);
  return wrap;
}

function makePlaylistRow(pl, index) {
  const btn = document.createElement('button');
  btn.type = 'button'; btn.className = 'pl-row'; btn.dataset.playlist = pl.id;
  btn.setAttribute('role', 'listitem');
  const idx = document.createElement('span'); idx.className = 'pl-row-idx'; idx.textContent = String(index + 1);
  const main = document.createElement('span'); main.className = 'pl-row-main';
  const title = document.createElement('span'); title.className = 'pl-row-title'; title.textContent = pl.name || '（未命名歌单）';
  const sub = document.createElement('span'); sub.className = 'pl-row-sub'; sub.textContent = (pl.tracks || []).length + ' 首 · 更新于 ' + fmtDate(pl.updated_at || pl.updatedAt);
  main.appendChild(title); main.appendChild(sub);
  const side = document.createElement('span'); side.className = 'pl-row-side'; side.textContent = '打开';
  btn.appendChild(idx); btn.appendChild(main); btn.appendChild(side);
  return btn;
}

function emptyHint(text) {
  const d = document.createElement('div'); d.className = 'pl-placeholder'; d.textContent = text; return d;
}

/** 拖拽排序适用页：歌单详情 / 播放队列。渲染层与 dragstart 守卫共用同一判据，避免分支漂移。 */
function isDragSortTab() {
  return (state.activeTab === 'playlists' && Boolean(state.activePlaylistId)) || state.activeTab === 'queue';
}

function renderList() {
  const list = byId('plList');
  if (!list) return;
  list.replaceChildren();
  const title = byId('plListTitle');
  const count = byId('plListCount');
  const head = title ? title.closest('.sg-card-head') : null;
  const tabs = { results: '搜索结果', queue: '播放队列', favorites: '我的收藏', playlists: '我的歌单', recent: '最近播放', local: '本地音乐' };
  let titleText = tabs[state.activeTab] || '音乐';
  let countText = '';
  if (state.activeTab === 'playlists' && !state.activePlaylistId) {
    // 歌单目录已由上方的极简卡片目录呈现：收起旧的逐行列表与外层重复标题。
    if (head) head.hidden = true;
    return;
  }
  if (head) head.hidden = false;
  list.hidden = false;
  const tracks = currentListTracks();
  if (state.activeTab === 'playlists') {
    const pl = state.playlists.find(x => x.id === state.activePlaylistId);
    titleText = '我的歌单 · ' + (pl ? pl.name : '');
  }
  countText = tracks.length + ' 首';
  if (title) title.textContent = titleText;
  if (count) count.textContent = countText;
  if (!tracks.length) {
    const hints = {
      results: '输入歌名或歌手，点击「搜索」开始找歌。结果来自上方已勾选的音源；取消勾选某些源可跳过它们。',
      queue: '播放队列还是空的。到「搜索结果」或「我的收藏」点曲目右侧三角形播放，或点「一键播放」整队载入。',
      favorites: '还没有收藏。点条目上的心形按钮，或在「正在播放」里点心形收藏当前曲目。',
      playlists: '这个歌单还是空的。先播放一首，回到这里点「把当前播放曲目加入歌单」。'
    };
    list.appendChild(emptyHint(hints[state.activeTab] || '暂无歌曲'));
  } else {
    const draggable = isDragSortTab();
    tracks.forEach((t, i) => {
      const row = makeRow(t, i);
      if (draggable) { row.draggable = true; row.dataset.dragIdx = String(i); }
      list.appendChild(row);
    });
  }
}

function renderPlaylistPanel() {
  const panel = byId('plPlaylistPanel');
  if (panel) panel.hidden = state.activeTab !== 'playlists';
  const fp = byId('plFolderPanel');
  if (fp) fp.hidden = state.activeTab !== 'favorites';
  renderMyPlaylists();
  renderFolderGrid();
  updateCurrentInfo();
}

function renderAll() {
  // 一键播放只在「搜索结果 / 播放队列 / 我的收藏」三个列表出现；歌单页不生效。
  const playAllBar = byId('plPlayAllBar');
  if (playAllBar) playAllBar.hidden = !['results', 'queue', 'favorites'].includes(state.activeTab);
  const localBar = byId('plLocalBar');
  if (localBar) localBar.hidden = state.activeTab !== 'local';
  document.querySelectorAll('#playerView #plSourceChips .pl-source').forEach(b => {
    const on = !!state.sourceEnabled[b.dataset.source];
    b.classList.toggle('on', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
  });
  document.querySelectorAll('#playerView [data-lib-tab]').forEach(b => {
    const on = b.dataset.libTab === state.activeTab;
    b.classList.toggle('on', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');
  });
  renderPlaylistPanel();
  renderList();
  updateCurrentInfo();
  updateQueueMeta();
  updateRepeatUI();
  updateVolumeUI();
  updateRateUI();
  updateFavState();
  updateTimeline();
  updateNowBitrate();
  if (state.detailOpen) updateDetailMeta();
}

// 双槽交叉换图：新封面解码完成前始终保留旧封面，播放开始重复渲染不清空已显示封面。
// 同源问题参考社区做法（ryokun6/ryos PR #1263）与 MDN HTMLImageElement.decode()：
// 缓存命中时 complete/naturalWidth 可立即判定，避免只依赖 onload 导致封面闪没。
function coverFor(track) {
  const box = byId('plCoverBox');
  const first = byId('plCover');
  const second = byId('plCoverNext');
  if (!box || !first || !second) return;
  const url = normalizeCoverUrl(track && track.cover);
  const token = ++state.coverToken;
  const active = first.classList.contains('is-active') ? first : (second.classList.contains('is-active') ? second : null);
  const inactive = active === first ? second : first;
  const clearSlot = slot => {
    slot.onload = null;
    slot.onerror = null;
    slot.classList.remove('is-active');
    slot.removeAttribute('src');
  };

  if (!url) {
    state.coverUrl = '';
    clearSlot(first);
    clearSlot(second);
    box.classList.remove('has-cover');
    return;
  }
  if (url === state.coverUrl && active) {
    clearSlot(inactive);
    return;
  }
  if (active && state.coverUrl === url && active.complete && active.naturalWidth > 0) {
    box.classList.add('has-cover');
    return;
  }

  const stillValid = () => state.coverToken === token && currentTrack() && currentTrack().id === track.id;
  const showInactive = () => {
    if (!stillValid()) return;
    if (active) {
      active.classList.remove('is-active');
      const old = active;
      const oldSrc = old.getAttribute('src');
      setTimeout(() => {
        if (!old.classList.contains('is-active') && old.getAttribute('src') === oldSrc) clearSlot(old);
      }, 250);
    }
    inactive.classList.add('is-active');
    box.classList.add('has-cover');
    state.coverUrl = url;
  };
  const failInactive = () => {
    if (!stillValid()) return;
    if (!active) box.classList.remove('has-cover');
  };

  clearSlot(inactive);
  inactive.src = toPlayableUrl(url);
  if (inactive.complete && inactive.naturalWidth > 0) { showInactive(); return; }
  if (typeof inactive.decode === 'function') {
    inactive.decode().then(showInactive).catch(() => {
      if (inactive.complete && inactive.naturalWidth > 0) showInactive();
      else failInactive();
    });
  } else {
    inactive.onload = showInactive;
    inactive.onerror = failInactive;
  }
}

function syncMiniBar(t) {
  const bar = byId('dlMiniBar');
  if (!bar) return;
  bar.hidden = !t;
  if (!t) return;
  const miniTitle = byId('dlMiniTitle');
  const miniSub = byId('dlMiniSub');
  const miniCover = byId('dlMiniCover');
  if (miniTitle) miniTitle.textContent = t.title || '（无标题）';
  if (miniSub) miniSub.textContent = (t.artist || '未知歌手') + (t.source ? ' · ' + sourceLabelOf(t) : '');
  const url = playableCoverUrl(normalizeCoverUrl(t.cover || (t.raw && t.raw.cover)));
  if (miniCover && url) miniCover.src = url;
}

function syncCurrentCover(t) {
  const img = byId('plSelectedCover'), fallback = byId('plSelectedCoverFallback');
  if (!img || !fallback) return;
  const src = t ? playableCoverUrl(normalizeCoverUrl(t.cover || (t.raw && t.raw.cover))) : '';
  if (!src) {
    img.onload = null; img.onerror = null;
    img.hidden = true; img.removeAttribute('src'); fallback.hidden = false;
    return;
  }
  fallback.hidden = false;
  img.onload = () => { img.hidden = false; fallback.hidden = true; };
  img.onerror = () => { img.hidden = true; fallback.hidden = false; };
  img.src = src;
  if (img.complete && img.naturalWidth > 0) { img.hidden = false; fallback.hidden = true; }
}

function renderNowPlaying() {
  const t = currentTrack();
  syncMiniBar(t);
  syncCurrentCover(t);
  const title = byId('plTitle');
  const artist = byId('plArtist');
  const album = byId('plAlbum');
  if (!t) {
    if (title) title.textContent = '尚未播放';
    if (artist) artist.textContent = state.queue.length ? '从队列里播放一首吧' : '先搜索并选择歌曲，再点「播放」';
    if (album) album.textContent = '';
    coverFor(null);
    document.documentElement.style.removeProperty('--sg-cover-accent');
    setPlayStateVisual('idle');
    updateFavState();
    return;
  }
  if (title) title.textContent = t.title || '（无标题）';
  if (artist) artist.textContent = t.artist || '未知歌手';
  if (album) album.textContent = t.album ? '专辑：' + t.album : '';
  coverFor(t);
  extractCoverAccent(playableCoverUrl(normalizeCoverUrl(t.cover || (t.raw && t.raw.cover))));
  updateFavState();
  scheduleLyrics();
}

const EQ_PRESETS = {
  flat: [0, 0, 0], pop: [2, 1, 3], rock: [4, -1, 3], classical: [3, 0, 2],
  jazz: [2, 2, 3], vocal: [-2, 4, 1], bass: [6, 0, -1]
};

function extractCoverAccent(url) {
  if (!url) return;
  const img = new Image();
  img.crossOrigin = 'anonymous';
  img.onload = () => {
    try {
      const c = document.createElement('canvas'); c.width = 16; c.height = 16;
      const ctx = c.getContext('2d'); ctx.drawImage(img, 0, 0, 16, 16);
      const d = ctx.getImageData(0, 0, 16, 16).data;
      let r = 0, g = 0, b = 0, n = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (d[i + 3] < 80) continue;
        const mx = Math.max(d[i], d[i + 1], d[i + 2]), mn = Math.min(d[i], d[i + 1], d[i + 2]);
        if (mx - mn < 24 || mx < 60) continue;
        r += d[i]; g += d[i + 1]; b += d[i + 2]; n++;
      }
      if (n) document.documentElement.style.setProperty('--sg-cover-accent',
        'rgba(' + Math.round(r / n) + ',' + Math.round(g / n) + ',' + Math.round(b / n) + ',.35)');
    } catch (e) { /* 跨域封面不可读时沿用默认取色 */ }
  };
  img.src = url;
}

function loadLocalJson(key, fallback) {
  try { const v = JSON.parse(localStorage.getItem(key)); return v == null ? fallback : v; }
  catch (e) { return fallback; }
}

function saveLocalJson(key, val) {
  try { localStorage.setItem(key, JSON.stringify(val)); } catch (e) { /* 隐私模式下忽略 */ }
}

function recordPlayHistory(t) {
  if (!t || !t.id) return;
  state.recent = [{ ...t, playedAt: Date.now() }, ...state.recent.filter(x => x.id !== t.id)].slice(0, 100);
  saveLocalJson('sg_recent', state.recent);
  state.playStats.plays = Number(state.playStats.plays || 0) + 1;
  saveLocalJson('sg_play_stats', state.playStats);
}

function recordPlayedSeconds() {
  if (!state.playStartedAt) return;
  const sec = Math.max(0, Math.round((Date.now() - state.playStartedAt) / 1000));
  state.playStartedAt = 0;
  if (!sec) return;
  state.playStats.ms = Number(state.playStats.ms || 0) + sec * 1000;
  saveLocalJson('sg_play_stats', state.playStats);
}

function ensureAudioGraph() {
  if (state.eqNodes || !audio) return Boolean(state.eqNodes);
  // 播放端用 CORS 模式加载，代理响应带 Access-Control-Allow-Origin；否则接入 Web Audio 后会被静音。
  if (!state.streamBase) { setStatus('音效与频谱需要本机音频代理已启动'); return false; }
  const AC = window.AudioContext || window.webkitAudioContext;
  if (!AC) return false;
  const ctx = new AC();
  state.audioCtx = ctx;
  if (ctx.state === 'suspended') ctx.resume().catch(() => {});
  const src = ctx.createMediaElementSource(audio);
  const lo = ctx.createBiquadFilter(); lo.type = 'lowshelf'; lo.frequency.value = 200;
  const mid = ctx.createBiquadFilter(); mid.type = 'peaking'; mid.frequency.value = 1000; mid.Q.value = 1;
  const hi = ctx.createBiquadFilter(); hi.type = 'highshelf'; hi.frequency.value = 3500;
  const an = ctx.createAnalyser(); an.fftSize = 128;
  src.connect(lo); lo.connect(mid); mid.connect(hi); hi.connect(an); an.connect(ctx.destination);
  state.eqNodes = { lo, mid, hi };
  state.analyser = an;
  applyEqPreset(state.eqPreset);
  return true;
}

function applyEqPreset(name) {
  state.eqPreset = EQ_PRESETS[name] ? name : 'flat';
  if (state.eqNodes) {
    const [l, m, h] = EQ_PRESETS[state.eqPreset];
    state.eqNodes.lo.gain.value = l;
    state.eqNodes.mid.gain.value = m;
    state.eqNodes.hi.gain.value = h;
  }
  setComboboxValue('plEqPreset', state.eqPreset);
}

/** 音乐可视化：常态 ↔ 图6 全屏形态。
 *  旧的小 canvas 频谱（240×36 蓝色细条）不再作为常态展示；可视化形态用
 *  MDN Web Audio Visualizations 的 AnalyserNode.getByteFrequencyData per-bin 数据
 *  驱动 canvas 径向声纹环；歌词舞台 perspective + translateZ 做近大远小；
 *  唱片旋转只由 is-playing 类切换 animation-play-state（暂停保持角度）。 */
function toggleVisualizer(force) {
  const page = byId('sgVisualizer');
  if (!page) return;
  const want = typeof force === 'boolean' ? force : !state.visualizer;
  const btn = byId('plBtnSpectrum');
  if (want === state.visualizer) return;
  state.visualizer = want;
  page.hidden = !want;
  document.body.classList.toggle('sg-viz-active', want);
  if (btn) btn.setAttribute('aria-pressed', want ? 'true' : 'false');
  if (want) {
    syncVisualizerMeta();
    vizLyricSig = '';
    paintVisualizerLyrics();
    startVisualizerEnergy();
    const close = byId('sgVizClose'); if (close) close.focus();
  } else {
    stopVisualizerEnergy();
    if (btn) btn.focus();
  }
}

// 兼容既有快捷键 action 名与旧调用点：语义已切换为「音乐可视化」。
function toggleSpectrum() { toggleVisualizer(); }

/** 标题形态：《曲名》+ 尾段红色强调（截图口径）。用 createElement/textContent
 *  写入，绝不拼 innerHTML；强调段从曲名本身取尾 2 字，不硬编码任何具体歌名。 */
function vizTitleMarkup(title) {
  const frag = document.createDocumentFragment();
  frag.appendChild(document.createTextNode('《'));
  const name = String(title || '未命名');
  if (name.length > 2) {
    frag.appendChild(document.createTextNode(name.slice(0, -2)));
    const em = document.createElement('span');
    em.className = 'sg-viz-em';
    em.textContent = name.slice(-2);
    frag.appendChild(em);
  } else {
    const em = document.createElement('span');
    em.className = 'sg-viz-em';
    em.textContent = name;
    frag.appendChild(em);
  }
  frag.appendChild(document.createTextNode('》'));
  return frag;
}

function syncVisualizerMeta() {
  const t = currentTrack();
  const title = byId('sgVizTitle'), sub = byId('sgVizSub'), img = byId('sgVizCover'), bg = document.querySelector('.sg-viz-bg');
  if (title) { title.replaceChildren(vizTitleMarkup(t ? (t.title || '未命名') : '尚未播放')); }
  if (sub) sub.textContent = t ? [t.artist || '未知歌手', t.album || ''].filter(Boolean).join(' · ') : '';
  const cover = t && t.cover ? playableCoverUrl(t.cover) : '';
  if (img) { if (cover) { img.src = cover; img.hidden = false; } else { img.removeAttribute('src'); img.hidden = true; } }
  if (bg) bg.style.backgroundImage = cover ? 'url("' + cover.replace(/"/g, '%22') + '")' : '';
}

/** 大字歌词：与详情页同源（state.lyricLines），高亮由 updateLyricHighlight 同步。
    只在「歌词内容变化」时重建 DOM；高亮变化只切 class + 位移 track。
    透视深度 --viz-depth 与错落 --viz-offset 由行与高亮行的距离确定，
    位移量由 offsetTop 布局坐标算出，不读过渡中的 getBoundingClientRect
    （真实 chromium 下 150ms 高频调度会累积漂移 31.4px 并方向反转）。 */
let vizLyricSig = '';
function vizLyricSignature(lines) {
  return lines.length + ':' + (lines[0] ? lines[0].text : '') + ':' +
         (lines.length ? lines[lines.length - 1].text : '');
}
const VIZ_DEPTH_STEP = 46;   // px per line of distance
const VIZ_MAX_DIST = 6;      // 距离超过 6 行不再加深，避免 z 超出 perspective
const VIZ_ROT = 4.5;         // 所有行（含高亮行）统一的整行倾斜角（deg）
const VIZ_SKEW_STEP = 12;    // 沿斜轴的递进量（px / 行）
const VIZ_CENTER_BASE = -48;  // 整体朝画面中心（左）收的基准量
const VIZ_CENTER_PULL = 20;   // 每远离一行额外往中心收的量
const VIZ_SKEW_LIMIT = 140;  // 夹住，防长行左溢或右溢
function vizOffsetFor(i, idx) {
  // 按「相对高亮行的有符号距离」沿斜轴递进：上方行往右、下方行往左，
  // 形成围绕高亮行的斜向阶梯，而不是 flex column 的等距竖列。
  // 再叠加朝画面中心的收拢：基准左移 + 越远的行越往中心收，避免整列贴右缘。
  const d = (idx == null || idx < 0) ? 0 : (i - idx);
  const dist = Math.abs(d);
  const raw = VIZ_CENTER_BASE - d * VIZ_SKEW_STEP - dist * VIZ_CENTER_PULL;
  return Math.max(-VIZ_SKEW_LIMIT, Math.min(VIZ_SKEW_LIMIT, raw));
}
function paintVisualizerLyrics() {
  if (!state.visualizer) return;
  const box = byId('sgVizLyrics'), track = byId('sgVizTrack');
  if (!box || !track) return;
  const lines = Array.isArray(state.lyricLines) ? state.lyricLines : [];
  const sig = vizLyricSignature(lines);
  if (sig !== vizLyricSig) {
    vizLyricSig = sig;
    track.replaceChildren();
    if (!lines.length) {
      const d = document.createElement('div');
      d.className = 'sg-viz-line';
      d.dataset.line = '0';
      d.style.setProperty('--viz-offset', '0px');
      const raw = byId('plLyrics');
      d.textContent = raw ? String(raw.textContent || '').trim() || '暂无歌词' : '暂无歌词';
      track.appendChild(d);
    } else {
      const frag = document.createDocumentFragment();
      lines.forEach((l, i) => {
        const d = document.createElement('div');
        d.className = 'sg-viz-line';
        d.dataset.line = String(i);
        d.style.setProperty('--viz-offset', vizOffsetFor(i, state.lyricIdx).toFixed(1) + 'px');
        d.textContent = l.text;
        frag.appendChild(d);
      });
      track.appendChild(frag);
    }
  }
  const idx = Number.isFinite(state.lyricIdx) ? state.lyricIdx : -1;
  // 高亮只切 class 并写深度/渐隐变量，节点不重建 → CSS transition 才有起点。
  track.querySelectorAll('.sg-viz-line').forEach(el => {
    const i = Number(el.dataset.line) || 0;
    const dist = idx < 0 ? Math.min(i, VIZ_MAX_DIST) : Math.min(Math.abs(i - idx), VIZ_MAX_DIST);
    el.style.setProperty('--viz-depth', (-dist * VIZ_DEPTH_STEP).toFixed(1) + 'px');
    el.style.setProperty('--viz-scale', (1 - dist * 0.055).toFixed(3));
    el.style.setProperty('--viz-fade', (0.72 - dist * 0.085).toFixed(3));
    // 整行刚体倾斜：所有行（含高亮行）同一角度，不再出现「当前播放行歪得不一样」。
    // 纵深由 --viz-scale 景深缩放、--viz-offset 斜向阶梯与中心收拢共同承担。
    el.style.setProperty('--viz-rot', (-VIZ_ROT).toFixed(2) + 'deg');
    el.style.setProperty('--viz-offset', vizOffsetFor(i, idx).toFixed(1) + 'px');
    el.classList.toggle('on', i === idx);
  });
  // 逐行滚动：只改 track 自身 transform，绝不调用 scrollIntoView（会滚动整条祖先链，
  // 上一轮已因此把底层主界面与控制台卷走）。用布局坐标，浏览器钳位。
  const active = track.querySelector('.sg-viz-line.on');
  if (!active) { box.style.setProperty('--viz-shift', '0px'); return; }
  const b = box.getBoundingClientRect();
  const S = track.offsetTop - box.offsetTop;   // 二者 offsetParent 同为 .sg-viz-inner
  const A = active.offsetTop + active.offsetHeight / 2;
  const shift = b.height / 2 - S - A;
  box.style.setProperty('--viz-shift', shift.toFixed(1) + 'px');
}

/* ---- 声纹环：per-bin 径向映射 ------------------------------------------
   依据：MDN AnalyserNode.getByteFrequencyData（Uint8Array 长度取
   frequencyBinCount=fftSize/2）、MDN《Visualizations with Web Audio API》的
   requestAnimationFrame + canvas 例；环形映射以 frequencyBinCount 为循环
   上限、把索引 i 映射到 i/N*2π 弧度，末端 (r + v*scale)·(cosθ,sinθ)。
   工程口径：对数分频段（低频细高频粗，贴合人耳）+ attack 快 / decay 慢
   的非对称平滑，避免「一闪就灭」；Uint8Array 与绘制缓冲预分配，RAF 热路径零分配。 */
const VIZ_BARS = 120;
const VIZ_ATTACK = 0.45, VIZ_DECAY = 0.12;
let vizBands = null;       // Float32Array(VIZ_BARS)，跨帧复用
let vizBinMap = null;      // 每根 bar 对应的 [start,end) bin 区间（对数分频）

function vizBuildBinMap(binCount) {
  const map = new Array(VIZ_BARS);
  // 只覆盖有意义的低频主体区，按对数把 bin 切成 VIZ_BARS 段
  const usable = Math.max(8, Math.min(binCount, Math.floor(binCount * 0.7)));
  for (let k = 0; k < VIZ_BARS; k++) {
    const a = Math.pow(usable, k / VIZ_BARS);
    const b = Math.pow(usable, (k + 1) / VIZ_BARS);
    let s = Math.floor(a), e = Math.max(s + 1, Math.floor(b));
    s = Math.min(s, usable - 1); e = Math.min(e, usable);
    map[k] = [s, e];
  }
  return map;
}

/** 无 analyser 时画静态刻度环（不伪称波动），并在 title 上留可读诊断。 */
function vizDrawStaticTicks() {
  const cv = byId('sgVizTicks'); if (!cv) return;
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const size = cv.clientWidth || cv.parentElement?.clientWidth || 460;
  cv.width = Math.round(size * dpr); cv.height = Math.round(size * dpr);
  const g = cv.getContext('2d'); if (!g) return;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, size, size);
  const cx = size / 2, cy = size / 2, r0 = size * 0.44, maxLen = size * 0.055;
  g.lineCap = 'round'; g.lineWidth = Math.max(1.5, size * 0.0055);
  g.strokeStyle = 'rgba(255,255,255,.78)';
  for (let k = 0; k < VIZ_BARS; k++) {
    const th = (k / VIZ_BARS) * Math.PI * 2 - Math.PI / 2;
    const len = maxLen * (0.28 + 0.16 * Math.sin(k * 0.7));
    g.beginPath();
    g.moveTo(cx + Math.cos(th) * r0, cy + Math.sin(th) * r0);
    g.lineTo(cx + Math.cos(th) * (r0 + len), cy + Math.sin(th) * (r0 + len));
    g.stroke();
  }
}

function vizDrawTicks() {
  const cv = byId('sgVizTicks'); if (!cv || !vizBands) return;
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const size = cv.clientWidth || cv.parentElement?.clientWidth || 460;
  if (cv.width !== Math.round(size * dpr)) {
    cv.width = Math.round(size * dpr); cv.height = Math.round(size * dpr);
  }
  const g = cv.getContext('2d'); if (!g) return;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, size, size);
  const cx = size / 2, cy = size / 2, r0 = size * 0.44, maxLen = size * 0.055;
  g.lineCap = 'round'; g.lineWidth = Math.max(1.5, size * 0.0055);
  for (let k = 0; k < VIZ_BARS; k++) {
    const v = vizBands[k];
    const th = (k / VIZ_BARS) * Math.PI * 2 - Math.PI / 2;
    const len = maxLen * (0.12 + v * 0.88);
    g.strokeStyle = 'rgba(255,255,255,' + (0.55 + v * 0.45).toFixed(3) + ')';
    g.shadowBlur = v > 0.55 ? size * 0.012 * v : 0;
    g.shadowColor = 'rgba(190,220,255,.85)';
    g.beginPath();
    g.moveTo(cx + Math.cos(th) * r0, cy + Math.sin(th) * r0);
    g.lineTo(cx + Math.cos(th) * (r0 + len), cy + Math.sin(th) * (r0 + len));
    g.stroke();
  }
}

function startVisualizerEnergy() {
  stopVisualizerEnergy();
  const page = byId('sgVisualizer');
  if (!ensureAudioGraph() || !state.analyser) {
    // 拿不到 analyser 时不伪造波动：静态环 + 可见诊断文字。
    vizDrawStaticTicks();
    const cv = byId('sgVizTicks');
    if (cv) cv.setAttribute('data-viz-state', 'static');
    if (page) page.setAttribute('data-viz-state', 'static');
    return;
  }
  if (page) page.setAttribute('data-viz-state', 'live');
  const bins = state.analyser.frequencyBinCount;
  const data = new Uint8Array(bins);          // 预分配一次
  vizBinMap = vizBuildBinMap(bins);
  if (!vizBands) vizBands = new Float32Array(VIZ_BARS);
  else vizBands.fill(0);
  const tick = () => {
    if (!state.visualizer) return;
    try { state.analyser.getByteFrequencyData(data); } catch (e) { return; }
    let sum = 0;
    for (let k = 0; k < VIZ_BARS; k++) {
      const seg = vizBinMap[k];
      let acc = 0;
      for (let j = seg[0]; j < seg[1]; j++) acc += data[j];
      const raw = Math.min(1, acc / (seg[1] - seg[0]) / 190);
      const prev = vizBands[k];
      // 非对称平滑：起得快、落得慢
      vizBands[k] = prev + (raw - prev) * (raw > prev ? VIZ_ATTACK : VIZ_DECAY);
      sum += vizBands[k];
    }
    const energy = Math.min(1, sum / VIZ_BARS * 1.6);
    if (page) page.style.setProperty('--viz-energy', energy.toFixed(3));
    vizDrawTicks();
    state.vizRaf = requestAnimationFrame(tick);
  };
  tick();
}

function stopVisualizerEnergy() {
  if (state.vizRaf) { cancelAnimationFrame(state.vizRaf); state.vizRaf = 0; }
  const page = byId('sgVisualizer');
  if (page) { page.style.removeProperty('--viz-energy'); page.removeAttribute('data-viz-state'); }
  const cv = byId('sgVizTicks');
  if (cv) {
    const g = cv.getContext('2d');
    if (g) g.clearRect(0, 0, cv.width, cv.height);
    cv.removeAttribute('data-viz-state');
  }
  if (vizBands) vizBands.fill(0);
}

/* 只读诊断钩子：让 chromium 验收脚本直接跑产品真实实现（不是语义复刻），
   不改变任何用户可见行为、不新增命令、不触碰 Rust 侧。 */
if (typeof window !== 'undefined') {
  window.__sgVizDiag = {
    paint: paintVisualizerLyrics,
    drawTicks: vizDrawTicks,
    drawStaticTicks: vizDrawStaticTicks,
    buildBinMap: vizBuildBinMap,
    offsetFor: vizOffsetFor,
    setIdx: (i) => { state.lyricIdx = i; },
    setActive: (v) => { state.visualizer = !!v; },
    setLines: (lines) => { state.lyricLines = lines; vizLyricSig = ''; },
    titleMarkup: vizTitleMarkup,
    getBands: () => vizBands,
    seedBands: (vals) => {
      if (!vizBands) vizBands = new Float32Array(VIZ_BARS);
      for (let k = 0; k < VIZ_BARS; k++) vizBands[k] = vals[k] || 0;
    },
    constants: () => ({ bars: VIZ_BARS, depthStep: VIZ_DEPTH_STEP, maxDist: VIZ_MAX_DIST,
                        attack: VIZ_ATTACK, decay: VIZ_DECAY,
                        rot: VIZ_ROT,
                        centerBase: VIZ_CENTER_BASE, centerPull: VIZ_CENTER_PULL })
  };
}

function setSleepTimer(value) {
  state.sleepAtEnd = value === 'track';
  state.sleepUntil = /^\d+$/.test(value) && Number(value) > 0 ? Date.now() + Number(value) * 60000 : 0;
  if (state.audioCtx && state.audioCtx.state === 'suspended') state.audioCtx.resume().catch(() => {});
  updateSleepNote();
}

function updateSleepNote() {
  const el = byId('plSleepNote'); if (!el) return;
  if (state.sleepAtEnd) el.textContent = '定时：播完本曲后暂停';
  else if (state.sleepUntil) el.textContent = '定时：约 ' + new Date(state.sleepUntil).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) + ' 暂停';
  else el.textContent = '';
}

function tickSleepTimer() {
  if (state.sleepUntil && Date.now() >= state.sleepUntil) {
    state.sleepUntil = 0;
    setComboboxValue('plSleepTimer', '0');
    updateSleepNote();
    if (state.phase === 'playing') handlePause();
    setStatus('定时关闭已到点，播放已暂停');
  } else updateSleepNote();
}

async function maybePrefetchNext() {
  if (state.prefetchFor || !audio || !Number.isFinite(audio.duration) || audio.duration <= 0) return;
  if (audio.duration - audio.currentTime > 8) return;
  const next = state.queue[state.currentIndex + 1];
  if (!next || next.id === state.prefetchFor) return;
  state.prefetchFor = next.id;
  const r = await resolveTrack(next, false);
  if (!r.ok || !r.value || !r.value.url) return;
  state.prefetchUrl = r.value.url;
  if (!state.prefetchAudioEl) {
    state.prefetchAudioEl = document.createElement('audio');
    state.prefetchAudioEl.preload = 'auto';
  }
  // CORS 属性必须在 src 之前设置才对该资源生效；接替后主节点不再重设（已加载完）。
  if (state.streamBase && state.streamToken) state.prefetchAudioEl.crossOrigin = 'anonymous';
  else state.prefetchAudioEl.removeAttribute('crossorigin');
  state.prefetchAudioEl.src = toPlayableUrl(state.prefetchUrl);
}

function durationForUi() {
  if (audio && Number.isFinite(audio.duration) && audio.duration > 0) return audio.duration;
  const t = currentTrack();
  return t && t.duration > 0 ? t.duration : 0;
}

function updateTimeline() {
  const dur = durationForUi();
  const pos = audio ? Math.max(0, Number(audio.currentTime) || 0) : 0;
  const elapsed = byId('plElapsed');
  const total = byId('plDuration');
  const seek = byId('plSeek');
  if (elapsed) elapsed.textContent = fmtTime(pos);
  if (total) total.textContent = fmtTime(dur);
  if (seek && !state.seeking) seek.value = dur > 0 ? String(Math.min(1000, Math.round(pos / dur * 1000))) : '0';
  if (seek) seek.disabled = dur <= 0;
  const meta = byId('plPositionMeta');
  if (meta) meta.textContent = '后端位置 ' + fmtTime(state.backendPositionUs / 1e6) + (dur > 0 && audio && Number.isFinite(audio.duration) ? ' · WebView 实际时长 ' + fmtTime(audio.duration) : '');
  if (state.detailOpen) updateDetailDockInfo();
}

/** 「正在播放」侧栏码率：与返回条目、详情页同一口径，缺值如实写「码率未知」。 */
function updateNowBitrate(resolved) {
  const el = byId('plNowBitrate'); if (!el) return;
  const t = currentTrack();
  const b = (resolved && Number(resolved.bitrate) > 0) ? Number(resolved.bitrate)
    : (t && Number(t.bitrate) > 0 ? Number(t.bitrate) : 0);
  el.textContent = '码率：' + (b > 0 ? b + ' kbps' : '码率未知');
  el.title = el.textContent;
}

function updateAudioMeta(resolved) {
  updateNowBitrate(resolved);
  const el = byId('plAudioMeta');
  if (!el) return;
  const dur = audio && Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : (currentTrack() && currentTrack().duration) || 0;
  if (!resolved) { el.textContent = '直链：未解析 · 实际时长：' + (dur > 0 ? fmtTime(dur) : '--'); return; }
  const kind = resolved.ext ? String(resolved.ext).toUpperCase() : '未知格式';
  const rate = resolved.bitrate ? ' · ' + resolved.bitrate + ' kbps' : '';
  const level = resolved.level ? ' · ' + resolved.level : '';
  el.textContent = '直链：' + kind + rate + level + ' · 实际时长：' + (dur > 0 ? fmtTime(dur) : '--');
}

async function refreshBackendPosition(snapshot) {
  let snap = snapshot;
  if (!snap) {
    const r = await rawInvoke('player_state');
    if (!r.ok || !r.value) return null;
    snap = r.value;
  }
  if (typeof snap.positionUs === 'number') state.backendPositionUs = snap.positionUs;
  updateTimeline();
  return snap;
}

function setAudioPhase(phase) {
  state.phase = phase;
  setPlayStateVisual(phase);
}

// 播放成功后预取下一首直链：只做一次后台请求，不 await、不弹错、不改播放状态。
// 队列末首或循环关闭时不取；缓存已有则跳过；并发预取用 prefetching 去重。
let prefetching = new Set();
function prefetchNext(current) {
  try {
    const i = state.queue.findIndex(t => t && t.id === (current && current.id));
    const next = state.queue[i + 1];
    if (!next || !next.id || state.resolved.has(next.id) || prefetching.has(next.id)) return;
    if (state.resolved.size > 64) return; // 不放大缓存
    prefetching.add(next.id);
    resolveTrack(next).catch(() => {}).finally(() => prefetching.delete(next.id));
  } catch (e) { /* 预取失败不影响播放 */ }
}

async function resolveTrack(track, force = false) {
  if (!track || !track.id) return { ok: false, error: '当前没有可解析的歌曲' };
  if (!force && state.resolved.has(track.id)) return { ok: true, value: state.resolved.get(track.id), cached: true };
  const r = await rawInvoke('player_resolve', { id: track.id });
  if (!r.ok) return { ok: false, error: r.error };
  const value = r.value;
  if (!value || typeof value.url !== 'string' || !/^https?:\/\//i.test(value.url)) {
    return { ok: false, error: '后端没有返回可用的 http(s) 播放地址' };
  }
  state.resolved.set(track.id, value);
  return { ok: true, value, cached: false };
}

async function syncPositionToBackend() {
  if (!audio || state.phase !== 'playing') return;
  const pos = Math.max(0, Number(audio.currentTime) || 0);
  const r = await rawInvoke('player_seek', { positionUs: Math.round(pos * 1e6) });
  if (r.ok) {
    state.backendPositionUs = Math.round(pos * 1e6);
    updateTimeline();
  }
}

async function loadAndPlayIndex(index, options = {}) {
  const track = state.queue[index];
  if (!track) { setOutput('队列里没有这一首', 'error'); return false; }
  const syncQueue = options.syncQueue !== false;
  const token = ++state.loadToken;
  state.currentIndex = index;
  state.phase = 'resolving';
  setPlayStateVisual('resolving');
  setOutput('正在向音源解析「' + (track.title || '当前歌曲') + '」的播放直链…', 'busy');
  const meta = byId('plAudioMeta'); if (meta) meta.textContent = '直链：解析中…';
  setLyricsText('正在加载歌词…');
  renderNowPlaying(); renderAll();

  if (syncQueue) {
    const q = await rawInvoke('player_set_queue', { tracks: state.queue, start: index });
    if (token !== state.loadToken) return false;
    if (!q.ok) { state.phase = 'error'; setPlayStateVisual('error'); setOutput('播放队列同步失败：' + q.error, 'error'); setStatus('打开歌曲失败：' + q.error); return false; }
    if (q.value && q.value.ok === false) { state.phase = 'error'; setPlayStateVisual('error'); setOutput('音源队列未被接受：' + (q.value.message || '未知原因'), 'error'); setStatus('打开歌曲失败：' + (q.value.message || '未知原因')); return false; }
  }

  const resolved = await resolveTrack(track);
  if (token !== state.loadToken) return false;
  if (!resolved.ok) {
    state.phase = 'error'; setPlayStateVisual('error');
    setOutput('解析失败：' + resolved.error, 'error');
    setStatus('无法播放「' + (track.title || track.id) + '」：' + resolved.error);
    updateAudioMeta(null);
    await rawInvoke('player_pause');
    return false;
  }
  if (token !== state.loadToken) return false;
  state.phase = 'loading'; setPlayStateVisual('loading');
  updateAudioMeta(resolved.value);
  setOutput(nativeAudioActive() ? '直链已解析，正在请求 Android Media3 播放层…' : '直链已解析，正在请求 WebView 音频输出…', 'busy');
  // gapless 双缓冲：命中预热节点时直接接替输出，跳过"重新 load → 重新缓冲"的间隙。
  // 严格采样级 gapless 需要 Web Audio/MSE；HTMLMediaElement 双缓冲消除的是取链与首字节间隙，口径见文档。
  const reused = activateGaplessBuffer(track.id);
  if (!reused) {
    audio.pause();
    audio.removeAttribute('src');
    audio.load();
    audio.preload = 'auto';
  }
  audio.volume = state.volume;
  audio.muted = state.muted;
  audio.defaultPlaybackRate = state.rate;
  audio.playbackRate = state.rate;
  await ensureStreamProxy();
  if (token !== state.loadToken) return false;
  if (state.streamBase && state.streamToken) audio.crossOrigin = 'anonymous';
  else audio.removeAttribute('crossorigin');
  if (reused) {
    // crossOrigin 已在预热节点 src 之前设置，此处不再重设（对已加载资源无效）。
    setOutput('gapless：已接替预热缓冲，无重新解析与重新缓冲间隙', 'busy');
  } else {
    audio.src = toPlayableUrl(resolved.value.url);
    if (state.prefetchFor === track.id && state.prefetchUrl) audio.src = toPlayableUrl(state.prefetchUrl);
  }
  state.prefetchFor = '';
  state.prefetchUrl = '';
  recordPlayHistory(track);
  if (!reused) { try { audio.load(); } catch (e) { /* autoplay/load failure is reported by error or play rejection below */ } }
  // S3：Android 上由 Media3 独占音频输出（INV-01）；不启动 WebView <audio>。
  if (nativeAudioActive()) {
    try {
      const r = await window.NativeAudio.play({
        url: toPlayableUrl(resolved.value.url),
        title: track.title || '',
        artist: track.artist || '',
        art: track.cover || '',
      });
      if (!r.ok) throw new Error(r.error || 'JNI 投递失败');
      if (token !== state.loadToken) return false;
      setAudioPhase('playing');
      setOutput('正在输出音频：Android Media3 播放层已开始播放', 'playing');
      setStatus('正在播放：' + displayTrack(track));
      const synced = await rawInvoke('player_play');
      if (!synced.ok || (synced.value && synced.value.ok === false)) {
        setStatus('音频已在本机播放；后端状态同步失败：' + ((synced.ok && synced.value && synced.value.message) || synced.error || '未知原因'));
      }
      syncBrowserMediaSession();
      prefetchNext(track);
      return true;
    } catch (err) {
      if (token !== state.loadToken) return false;
      state.phase = 'error'; setPlayStateVisual('error');
      setAudioPhase('error'); setOutput('播放层启动失败：' + ((err && err.message) || String(err)), 'error');
      setStatus('播放层启动失败：' + ((err && err.message) || String(err)));
      await rawInvoke('player_pause');
      return false;
    }
  }
  try {
    await audio.play();
    if (token !== state.loadToken) return false;
    setAudioPhase('playing');
    setOutput('正在输出音频：WebView 媒体引擎已开始播放', 'playing');
    setStatus('正在播放：' + displayTrack(track));
    const synced = await rawInvoke('player_play');
    if (!synced.ok || (synced.value && synced.value.ok === false)) {
      setStatus('音频已在本机播放；后端状态同步失败：' + ((synced.ok && synced.value && synced.value.message) || synced.error || '未知原因'));
    }
    await syncPositionToBackend();
    syncBrowserMediaSession();
    // 提速：后台预取下一首直链并写进缓存，切歌时省一次音源解析 RTT。
    // 纯加速路径：失败静默留空，下一切歌仍走正常解析，不改任何状态与文案。
    prefetchNext(track);
    return true;
  } catch (err) {
    if (token !== state.loadToken) return false;
    const name = err && err.name ? err.name : '';
    if (name === 'AbortError') return false;
    state.phase = 'error'; setPlayStateVisual('error');
    // 与 audio 的 error 事件同口径：丢弃失效直链，保证点「播放」重试会重新解析，
    // 而不是命中 state.resolved 里的坏地址（此前 catch 分支漏了这一步）。
    if (track && track.id) state.resolved.delete(track.id);
    console.error('WebView 音频输出失败：', err);
    const raw = (err && err.message) || String(err);
    const native = audio.error ? mediaErrorText(audio.error) : '';
    const reason = name === 'NotAllowedError'
      ? 'WebView 拒绝了自动播放，请再次点「播放」或检查系统音频输出'
      : (native ? native + '（' + raw + '）' : raw);
    setOutput('音频未能开始输出：' + reason, 'error');
    setStatus('播放失败：' + reason);
    await rawInvoke('player_pause');
    return false;
  }
}

async function startQueue(tracks, startIndex = 0, usePlaylistCommand = false) {
  if (!Array.isArray(tracks) || !tracks.length) { setStatus('当前列表没有可播放的曲目'); return; }
  state.loadToken++;
  audio.pause(); audio.removeAttribute('src'); audio.load();
  state.queue = tracks.map(normalizeTrack);
  state.lyricsFor = '';
  state.currentIndex = Math.max(0, Math.min(state.queue.length - 1, Number(startIndex) || 0));
  state.phase = 'resolving';
  state.resolved.clear();
  renderAll();
  if (usePlaylistCommand) {
    // playlist_to_queue 已把歌单写入后端队列，这里不再重复 set_queue。
    return await loadAndPlayIndex(state.currentIndex, { syncQueue: false });
  }
  return await loadAndPlayIndex(state.currentIndex, { syncQueue: true });
}

async function loadNextFromBackend(manual) {
  if (!state.queue.length) { if (manual) setStatus('播放队列为空，点「一键播放」或点曲目右侧三角形'); return false; }
  const cur = state.currentIndex;
  const next = await rawInvoke('player_next', {});
  if (!next.ok) {
    state.phase = 'error'; setAudioPhase('error'); setOutput('切换下一首失败：' + next.error, 'error');
    setStatus('切换下一首失败：' + next.error);
    audio.pause();
    return false;
  }
  const stateRes = await rawInvoke('player_state');
  if (!stateRes.ok || !stateRes.value) { setStatus('切换后无法读取播放状态：' + stateRes.error); return false; }
  const snap = stateRes.value;
  state.backendPositionUs = Number(snap.positionUs) || 0;
  if ((next.value && next.value.ok === false) || (snap.playbackStatus === 'Stopped' && snap.index === cur)) {
    // 无下一首且未循环：停止真实音频，不伪造一首新歌。
    state.loadToken++;
    state.phase = 'ended'; autoAdvance = false;
    audio.pause(); audio.removeAttribute('src'); audio.load();
    setAudioPhase('ended');
    const endText = (next.value && next.value.message) || '播放队列已到末尾，没有下一首了';
    setOutput(endText, '');
    setStatus(manual ? endText : '已到队尾' + (state.shuffle ? '（随机顺序）' : ''));
    renderAll();
    return false;
  }
  if (next.value && next.value.ok === false) {
    if (manual) setStatus(next.value.message || '无法切换下一首');
    return false;
  }
  if (typeof snap.index !== 'number' || snap.index < 0 || snap.index >= state.queue.length) {
    setStatus('后端返回的队列位置无效'); return false;
  }
  return await loadAndPlayIndex(snap.index, { syncQueue: false });
}

let autoAdvance = false;

async function advanceAfterEnded() {
  if (autoAdvance) return;
  autoAdvance = true;
  try {
    const ok = await loadNextFromBackend(false);
    if (!ok && state.phase !== 'ended') {
      setOutput('当前歌曲播放结束后未能继续下一首', 'error');
      setStatus('自动切歌失败'); 
    }
  } finally { autoAdvance = false; }
}

async function handlePrevious() {
  if (!state.queue.length) { setStatus('播放队列为空，先选歌并开始播放'); return; }
  const r = await rawInvoke('player_prev', {});
  if (!r.ok) {
    state.phase = 'error'; setAudioPhase('error'); setOutput('切换上一首失败：' + r.error, 'error');
    setStatus('切换上一首失败：' + r.error); audio.pause(); return;
  }
  const st = await rawInvoke('player_state');
  if (!st.ok || !st.value) { setStatus('切换后无法读取播放状态：' + st.error); return; }
  const snap = st.value;
  state.backendPositionUs = Number(snap.positionUs) || 0;
  if ((r.value && r.value.ok === false) || snap.playbackStatus === 'Stopped') {
    state.loadToken++;
    state.phase = 'ended'; autoAdvance = false;
    audio.pause(); audio.removeAttribute('src'); audio.load();
    setAudioPhase('ended'); setOutput('已经回到队列开头，没有上一首了', '');
    setStatus(r.value && r.value.message ? r.value.message : '已到队首'); renderAll(); return;
  }
  if (typeof snap.index !== 'number' || snap.index < 0 || snap.index >= state.queue.length) { setStatus('后端返回的队列位置无效'); return; }
  await loadAndPlayIndex(snap.index, { syncQueue: false });
}

async function handleTogglePlay() {
  if (state.phase === 'playing' && !audio.paused) { await handlePause(); return; }
  if (state.phase === 'resolving' || state.phase === 'loading') { await handlePause(); return; }
  const cur = currentTrack();
  if (!cur) {
    if (state.queue.length) await loadAndPlayIndex(0, { syncQueue: true });
    else setStatus('还没有播放队列：点「一键播放」或点曲目右侧三角形');
    return;
  }
  if (state.phase === 'paused' || (state.phase === 'playing' && audio.paused)) {
    if (!audio.getAttribute('src')) { await loadAndPlayIndex(state.currentIndex, { syncQueue: true }); return; }
    if (nativeAudioActive()) {
      const r = await window.NativeAudio.resume();
      if (!r.ok) { setStatus('恢复播放失败：' + r.error); return; }
      setAudioPhase('playing'); setOutput('正在输出音频：Android Media3 播放层已恢复播放', 'playing'); setStatus('继续播放：' + displayTrack(cur));
      await rawInvoke('player_play');
      syncBrowserMediaSession();
      return;
    }
    try {
      await audio.play();
      setAudioPhase('playing'); setOutput('正在输出音频：WebView 媒体引擎已恢复播放', 'playing'); setStatus('继续播放：' + displayTrack(cur));
      const synced = await rawInvoke('player_play');
      if (!synced.ok || (synced.value && synced.value.ok === false)) setStatus('音频已恢复播放；后端状态同步失败：' + ((synced.ok && synced.value && synced.value.message) || synced.error || '未知原因'));
      await syncPositionToBackend(); syncBrowserMediaSession();
    } catch (err) {
      audio.pause();
      await rawInvoke('player_pause');
      const reason = (err && err.message) || String(err);
      setAudioPhase('error'); setOutput('恢复播放失败：' + reason, 'error'); setStatus('恢复播放失败：' + reason);
    }
    return;
  }
  if (state.phase === 'idle' || state.phase === 'ended' || state.phase === 'error') {
    await loadAndPlayIndex(state.currentIndex, { syncQueue: true });
    return;
  }
  await handleTogglePlay();
}

async function handlePause() {
  if (!audio || !audio.getAttribute('src')) {
    if (state.phase === 'resolving' || state.phase === 'loading') {
      state.loadToken++; await rawInvoke('player_pause'); state.phase = 'paused'; setAudioPhase('paused');
      setOutput('已取消本次加载并暂停', ''); setStatus('已暂停加载'); renderAll();
    } else setStatus('当前没有正在播放的音频');
    return;
  }
  if (state.phase !== 'paused') {
    if (nativeAudioActive()) window.NativeAudio.pause();
    else audio.pause();
  }
  state.phase = 'paused';
  const r = await rawInvoke('player_pause');
  setPlayStateVisual('paused'); setOutput('已暂停；已保留当前播放位置', '');
  if (!r.ok || (r.value && r.value.ok === false)) setStatus('音频已在本机暂停；后端状态同步失败：' + ((r.ok && r.value && r.value.message) || r.error || '未知原因'));
  else setStatus('已暂停：' + displayTrack(currentTrack() || { title: '当前歌曲' }));
  syncBrowserMediaSession();
  renderAll();
}

async function handleStop() {
  state.loadToken++;
  state.phase = 'idle';
  if (nativeAudioActive()) window.NativeAudio.stop();
  if (audio && audio.getAttribute('src')) { audio.pause(); audio.removeAttribute('src'); audio.load(); }
  state.resolved.clear();
  const r = await rawInvoke('player_stop');
  state.backendPositionUs = 0;
  setAudioPhase('idle'); setOutput('音频已停止，已释放当前直链', '');
  setStatus(r.ok ? '已停止播放' : '本地音频已停止；后端停止失败：' + r.error);
  syncBrowserMediaSession();
  updateAudioMeta(null); updateTimeline(); renderAll();
  setLyricsText('播放后自动加载歌词');
}

async function handleSeekCommit() {
  state.seeking = false;
  const seek = byId('plSeek');
  if (!seek || !audio) return;
  const dur = durationForUi();
  if (!(dur > 0)) { setStatus('音频时长尚未就绪，暂时不能定位'); updateTimeline(); return; }
  if (!audio.getAttribute('src')) { setStatus('当前没有已解析的音频，先点「播放」'); updateTimeline(); return; }
  const target = Math.max(0, Math.min(dur, Number(seek.value) / 1000 * dur));
  if (nativeAudioActive()) {
    const r = await window.NativeAudio.seek(Math.round(target * 1000));
    if (r.ok) {
      const b = await rawInvoke('player_seek', { positionUs: Math.round(target * 1e6) });
      if (b.ok) { state.backendPositionUs = Math.round(target * 1e6); updateTimeline(); }
      setStatus('已跳转到 ' + fmtTime(target));
    } else setStatus('跳转失败：' + r.error);
    return;
  }
  try {
    audio.currentTime = target;
    const r = await rawInvoke('player_seek', { positionUs: Math.round(target * 1e6) });
    if (r.ok) { state.backendPositionUs = Math.round(target * 1e6); updateTimeline(); setStatus('已跳转到 ' + fmtTime(target)); }
    else setStatus('音频已跳转，但后端位置同步失败：' + r.error);
  } catch (err) {
    setStatus('跳转失败：' + ((err && err.message) || String(err)));
  }
  state.seeking = false;
}

let volumeTimer = 0;
function scheduleVolumeSync() {
  clearTimeout(volumeTimer);
  volumeTimer = setTimeout(async () => {
    const r = await rawInvoke('player_set_volume', { volume: state.muted ? 0 : state.volume });
    if (!r.ok) setStatus('音量已在本机生效，但后端同步失败：' + r.error);
    else if (r.value && r.value.ok === false) setStatus('音量后端同步：' + (r.value.message || '未接受'));
  }, 80);
}

function onVolumeInput() {
  const s = byId('plVolume');
  if (!s) return;
  const v = Math.max(0, Math.min(100, Number(s.value) || 0)) / 100;
  state.volume = v;
  if (v > 0) { state.lastVolume = v; if (state.muted) state.muted = false; }
  if (v === 0) state.muted = true;
  if (audio) { audio.volume = state.volume; audio.muted = state.muted; }
  updateVolumeUI(); scheduleVolumeSync();
}

async function toggleMute() {
  if (state.muted) { if (state.volume === 0) state.volume = state.lastVolume || 0.7; state.muted = false; }
  else { if (state.volume > 0) state.lastVolume = state.volume; state.muted = true; }
  if (audio) { audio.volume = state.volume; audio.muted = state.muted; }
  updateVolumeUI();
  const r = await rawInvoke('player_set_volume', { volume: state.muted ? 0 : state.volume });
  if (!r.ok) setStatus('静音已在本机生效，但后端同步失败：' + r.error); else setStatus(state.muted ? '已静音（WebView 输出静音）' : '已取消静音，音量 ' + Math.round(state.volume * 100) + '%');
}

async function chooseRate(rate) {
  const rnum = Number(rate);
  if (!(rnum > 0)) return;
  state.rate = rnum;
  if (audio) { audio.defaultPlaybackRate = rnum; audio.playbackRate = rnum; }
  updateRateUI();
  const r = await rawInvoke('player_set_rate', { rate: rnum });
  if (!r.ok) setStatus('倍速已在本机生效，但后端同步失败：' + r.error);
  else if (r.value && r.value.ok === false) setStatus('倍速后端同步：' + (r.value.message || '未接受'));
  else setStatus('播放倍速：' + rnum + '×' + (state.phase === 'playing' ? '（已应用到 WebView 音频）' : ''));
}

async function chooseRepeat(mode) {
  if (!Object.prototype.hasOwnProperty.call(REPEAT_LABELS, mode)) return;
  const r = await rawInvoke('player_set_repeat', { mode });
  if (!r.ok) { setStatus('切换循环模式失败：' + r.error); return; }
  if (r.value && r.value.ok === false) { setStatus('切换循环模式失败：' + (r.value.message || '后端未接受')); return; }
  state.repeatMode = mode; updateRepeatUI();
  setStatus('循环模式：' + REPEAT_LABELS[mode] + (state.phase === 'playing' ? '（已同步到播放队列）' : ''));
}

async function toggleShuffle() {
  const next = !state.shuffle;
  const r = await rawInvoke('player_set_shuffle', { enabled: next });
  if (!r.ok) { setStatus('切换随机失败：' + r.error); return; }
  if (r.value && r.value.ok === false) { setStatus('切换随机失败：' + (r.value.message || '后端未接受')); return; }
  state.shuffle = next; updateRepeatUI();
  setStatus(next ? '随机已开：下一首按后端的顺序推进（不是重新洗牌）' : '随机已关：按队列顺序播放');
}

function buildBrowserSessionMetadata(track) {
  return new MediaMetadata({
    title: track.title || '（无标题）', artist: track.artist || '未知歌手', album: track.album || '',
    artwork: playableCoverUrl(track.cover) ? [{ src: playableCoverUrl(track.cover) }] : []
  });
}

// 媒体会话实现质量：控制面只搬元数据/状态/指令，不碰音频样本，故与音质正交。
// 把「一次性安装动作处理器」「轻量 positionState」「重建元数据与状态」拆开，
// 避免每次 state 同步都重建 MediaMetadata / 反复 setActionHandler。
let mediaSessionHandlersInstalled = false;

function mediaSessionSeekTo(pos) {
  if (!audio || !(durationForUi() > 0)) return;
  const p = Math.max(0, Math.min(durationForUi(), Number(pos) || 0));
  audio.currentTime = p;
  rawInvoke('player_seek', { positionUs: Math.round(p * 1e6) });
}

function installMediaSessionHandlers() {
  if (mediaSessionHandlersInstalled || !('mediaSession' in navigator)) return;
  try {
    const ms = navigator.mediaSession;
    ms.setActionHandler('play', () => { handleTogglePlay(); });
    ms.setActionHandler('pause', () => { handlePause(); });
    ms.setActionHandler('stop', () => { handleStop(); });
    ms.setActionHandler('previoustrack', () => { handlePrevious(); });
    ms.setActionHandler('nexttrack', () => { loadNextFromBackend(true); });
    ms.setActionHandler('seekto', details => mediaSessionSeekTo(details && details.seekTime));
    // Media Session 标准动作：seekOffset 缺省按规范取 10 秒。
    ms.setActionHandler('seekbackward', details => {
      const off = Number(details && details.seekOffset) > 0 ? Number(details.seekOffset) : 10;
      mediaSessionSeekTo((audio && audio.currentTime || 0) - off);
    });
    ms.setActionHandler('seekforward', details => {
      const off = Number(details && details.seekOffset) > 0 ? Number(details.seekOffset) : 10;
      mediaSessionSeekTo((audio && audio.currentTime || 0) + off);
    });
    mediaSessionHandlersInstalled = true;
  } catch (e) { /* some WebView versions do not expose every action handler */ }
}

function updateMediaSessionPosition() {
  if (!('mediaSession' in navigator) || !audio) return;
  const dur = durationForUi();
  if (!(dur > 0) || !Number.isFinite(audio.duration)) return;
  try {
    navigator.mediaSession.setPositionState({
      duration: dur, playbackRate: state.rate,
      position: Math.max(0, Math.min(dur, audio.currentTime || 0))
    });
  } catch (e) { /* 部分 WebView 不实现 setPositionState */ }
}

function syncBrowserMediaSession() {
  if (!('mediaSession' in navigator)) return false;
  const t = currentTrack();
  if (!t) { try { navigator.mediaSession.metadata = null; navigator.mediaSession.playbackState = 'none'; } catch (e) {} return false; }
  try {
    navigator.mediaSession.metadata = buildBrowserSessionMetadata(t);
    // Media Session 只允许 none / paused / playing 三态；ended、loading、error 一律 none。
    navigator.mediaSession.playbackState = state.phase === 'playing' ? 'playing' : (state.phase === 'paused' ? 'paused' : 'none');
    installMediaSessionHandlers();
    updateMediaSessionPosition();
    return true;
  } catch (e) { return false; }
}

// 逐字 LRC（enhanced LRC / A2 扩展，QQ、酷狗常见）会在每个字前加 [mm:ss.xx]，
// 直接塞进 <pre> 就是一屏时间戳。这里只做显示层归一化，不改后端返回的 LRC 原文：
// 剥离时间标签与 [ti:]/[ar:] 等元数据，把被折行的短片段合并成可读的句子。
// 合并是启发式（按长度与句末标点断行），不保证逐字时间轴，也不伪造歌词内容。
function cleanLyrics(raw) {
  const TIME = /\[\d{1,3}:\d{2}(?:[.:]\d{1,3})?\]/g;
  const META = /^\[(?:ti|ar|al|au|by|offset|length|re|ve|total|@[\w-]+)\s*:[^\]]*\]/i;
  const STOP = /[，。！？；：,.!?;:)）\]】」』]$/;
  const out = [];
  let pending = '';
  const flush = () => { if (pending.trim()) out.push(pending.trim()); pending = ''; };
  for (const rawLine of String(raw || '').replace(/\r\n?/g, '\n').split('\n')) {
    const line = rawLine.replace(META, '').trim();
    if (!line) continue;
    const body = line.replace(TIME, '').replace(/\s+/g, ' ').trim();
    if (!body) continue; // 纯时间戳行（间奏）
    const sep = /[A-Za-z0-9]$/.test(pending) && /^[A-Za-z0-9]/.test(body) ? ' ' : '';
    pending = pending ? pending + sep + body : body;
    if (pending.length >= 12 || STOP.test(body)) flush();
  }
  flush();
  return out.join('\n');
}

function scheduleLyrics() {
  const t = currentTrack();
  if (!t) {
    state.lyricsFor = '';
    state.lyricRaw = '';
    state.lyricsToken++;
    setLyricsText('播放后自动加载歌词');
    return;
  }
  if (state.lyricsFor === t.id) return;
  state.lyricsFor = t.id;
  loadLyrics();
}

async function loadLyrics() {
  const t = currentTrack();
  if (!t) { setStatus('先播放一首歌曲，歌词会自动加载'); return; }
  const token = ++state.lyricsToken;
  setLyricsText('正在加载歌词…');
  const r = await rawInvoke('player_lyrics', { id: t.id });
  if (token !== state.lyricsToken) return; // 切歌后旧响应作废
  if (!r.ok) {
    setLyricsText('歌词加载失败：' + r.error);
    setStatus('加载歌词失败：' + r.error); return;
  }
  const out = r.value;
  const text = out && typeof out.lyrics === 'string' ? out.lyrics.trim() : '';
  if (text) {
    state.lyricRaw = text;
    const clean = cleanLyrics(text);
    setLyricsText(clean || '暂无可用歌词（歌词只有时间标签）');
    setStatus('已自动加载《' + (t.title || '当前歌曲') + '》歌词');
  } else {
    const why = (out && out.message) || '该歌曲没有返回歌词';
    setLyricsText('暂无可用歌词（' + why + '）');
    setStatus('暂无歌词：' + why);
  }
}

async function showMprisData() {
  const box = byId('plInspector');
  if (!box) return;
  const r = await rawInvoke('player_mpris');
  if (!r.ok) { box.hidden = false; box.textContent = '读取 MPRIS 数据失败：' + r.error; setStatus('读取 MPRIS 数据失败：' + r.error); return; }
  box.hidden = false; box.textContent = JSON.stringify(r.value, null, 2);
  setStatus('这是后端 PlayerState 的 MPRIS 数据映射，仅展示数据；本程序尚未注册系统 D-Bus/MPRIS 服务。');
}

async function resolveCurrentExplicit() {
  const t = currentTrack();
  if (!t) { setStatus('当前没有歌曲：先选中并开始播放一首，或从队列里点选'); return; }
  setStatus('正在解析「' + displayTrack(t) + '」的直链…');
  const r = await resolveTrack(t, true);
  if (!r.ok) { setOutput('解析失败：' + r.error, 'error'); setStatus('解析失败：' + r.error); return; }
  updateAudioMeta(r.value);
  setStatus('直链已解析：' + (r.value.ext || '未知格式') + (r.value.bitrate ? ' / ' + r.value.bitrate + ' kbps' : '') + (r.value.level ? ' / ' + r.value.level : '') + (r.value.expiresAt ? '，有效期至 ' + r.value.expiresAt : ''));
}

async function refreshFavorites() {
  const r = await rawInvoke('favorite_list');
  if (!r.ok || !Array.isArray(r.value)) { setStatus('读取收藏失败：' + (r.error || '返回格式无效')); return false; }
  state.favorites = r.value;
  // 红心 = 曲目属于至少一个收藏夹；展平视图天然去重，一首可在多个夹。
  state.favoriteIds = new Set(r.value.map(f => normalizeTrack(f.track || f).id).filter(Boolean));
  renderPlaylistPanel(); renderList(); updateFavState();
  return true;
}

async function refreshPlaylists() {
  const r = await rawInvoke('playlist_list');
  if (!r.ok || !Array.isArray(r.value)) { setStatus('读取歌单失败：' + (r.error || '返回格式无效')); return false; }
  state.playlists = r.value.map(p => ({ ...p, tracks: Array.isArray(p.tracks) ? p.tracks.map(normalizeTrack) : [] }));
  if (state.activePlaylistId && !state.playlists.some(p => p.id === state.activePlaylistId)) state.activePlaylistId = null;
  const active = state.playlists.find(p => p.id === state.activePlaylistId);
  const nameInput = byId('plPlaylistName');
  if (nameInput && active) nameInput.value = active.name || '';
  renderPlaylistPanel(); renderList(); renderMyPlaylists();
  return true;
}

async function refreshStats() {
  const r = await rawInvoke('library_stats');
  const el = byId('plLibStats');
  if (!r.ok || !r.value) {
    if (el) el.textContent = '音乐库状态读取失败：' + r.error;
    return false;
  }
  if (!el) return true;
  const s = r.value;
  el.textContent = '收藏 ' + (s.favorites || 0) + ' 首 · 歌单 ' + (s.playlists || 0) + ' 个 · 曲库 ' + (s.tracks || 0) + ' 首';
  el.title = s.path ? ('音乐库文件：' + s.path) : '';
  return true;
}

async function refreshLibrary(announce = false) {
  const favoritesOk = await refreshFavorites();
  const foldersOk = await refreshFolders();
  const playlistsOk = await refreshPlaylists();
  const statsOk = await refreshStats();
  state.hasLoadedLibrary = true;
  renderAll();
  const allOk = favoritesOk && foldersOk && playlistsOk && statsOk;
  if (announce && allOk) setStatus('音乐库已刷新：收藏 ' + state.favorites.length + ' 首 · 收藏夹 ' + state.folders.length + ' 个 · 歌单 ' + state.playlists.length + ' 个');
  else if (announce) setStatus('音乐库仅部分读取成功：请查看状态栏中的具体失败原因');
  return allOk;
}

async function toggleFavoriteCurrent() {
  const t = currentTrack();
  if (!t) { setStatus('当前没有播放的歌曲'); return; }
  // 空心 → 默认收藏夹；红心 → 从所有收藏夹移出（回到空心）。
  await favoriteCurrent(state.favoriteIds.has(t.id));
  await refreshFolders();
  updateCurrentInfo();
}

async function toggleFavoriteById(id) {
  const t = currentListTracks().find(x => x.id === id);
  if (!t) { setStatus('列表里已找不到这首歌'); return; }
  const remove = state.favoriteIds.has(id);
  const r = await rawInvoke(remove ? 'favorite_remove' : 'favorite_add', remove ? { id } : { track: toTrackRef(t) });
  if (!r.ok || (r.value && r.value.ok === false)) {
    setStatus((remove ? '取消收藏失败：' : '收藏失败：') + ((r.ok && r.value && r.value.message) || r.error || '后端未接受'));
    return;
  }
  await Promise.all([refreshFavorites(), refreshFolders(), refreshStats()]); updateCurrentInfo();
  setStatus((remove ? '已从所有收藏夹移出：' : '已收藏进默认收藏夹：') + displayTrack(t));
}

async function favoriteCurrent(remove) {
  const t = currentTrack();
  if (!t) { setStatus('当前没有歌曲：先选中并开始播放一首'); return; }
  const r = await rawInvoke(remove ? 'favorite_remove' : 'favorite_add', remove ? { id: t.id } : { track: toTrackRef(t) });
  if (!r.ok) { setStatus((remove ? '取消收藏失败：' : '收藏失败：') + r.error); return; }
  const out = r.value;
  if (out && out.ok === false) { setStatus((remove ? '取消收藏未完成：' : '收藏未完成：') + (out.message || '后端未接受')); await refreshFavorites(); return; }
  await Promise.all([refreshFavorites(), refreshStats()]);
  setStatus((remove ? '已从所有收藏夹移出：' : '已收藏进默认收藏夹：') + displayTrack(t));
}

async function clearQueue() {
  if (!state.queue.length) { setStatus('播放队列已经是空的'); return; }
  state.loadToken++;
  if (audio && audio.getAttribute('src')) { audio.pause(); audio.removeAttribute('src'); audio.load(); }
  state.resolved.clear(); state.queue = []; state.currentIndex = -1; state.backendPositionUs = 0;
  state.phase = 'idle';
  const r = await rawInvoke('player_set_queue', { tracks: [], start: null });
  const backendEmpty = r.ok && r.value && r.value.ok !== false;
  setAudioPhase('idle'); setOutput('音频已停止：播放队列已清空，可重新选歌', '');
  syncBrowserMediaSession(); updateAudioMeta(null); updateTimeline(); renderAll();
  setStatus(backendEmpty ? '播放队列已清空，已停止输出' : '本机队列已清空；后端队列清空失败：' + (r.ok ? ((r.value && r.value.message) || '后端未接受') : r.error));
}

async function switchTab(tab) {
  if (!['results', 'queue', 'favorites', 'playlists', 'recent', 'local'].includes(tab)) return;
  if (state.activeTab === 'playlists' && tab === 'playlists') state.activePlaylistId = null;
  state.activeTab = tab;
  const folderPanel = byId('plFolderPanel');
  if (folderPanel) folderPanel.hidden = tab !== 'favorites';
  if (tab === 'favorites') { await refreshFavorites(); await refreshFolders(); }
  else if (tab === 'playlists') { await refreshPlaylists(); await refreshStats(); }
  renderAll();
}

async function performSearch() {
  const input = byId('plQuery');
  const q = String((input && input.value) || '').trim();
  if (!q) { setStatus('请先输入歌名或歌手'); if (input) input.focus(); return; }
  const sources = { ...state.sourceEnabled };
  if (!Object.values(sources).some(Boolean)) { setStatus('请至少勾选一个要搜索的音源'); return; }
  const token = ++state.searchToken;
  const btnSearch = byId('plBtnSearch');
  if (btnSearch) btnSearch.disabled = true;
  setStatus('正在搜索「' + q + '」：已选 ' + Object.entries(sources).filter(([, v]) => v).length + ' 个音源，各上游响应时间不同，请稍候…');
  const r = await rawInvoke('trial_dual', { songs: [q], options: sources });
  if (token !== state.searchToken) return false;
  if (btnSearch) btnSearch.disabled = false;
  if (!r.ok) { setStatus('搜索失败：' + r.error); return false; }
  const res = r.value;
  if (!res || typeof res !== 'object') { setStatus('搜索失败：后端没有返回结果'); return false; }
  await ensureStreamProxy();
  if (token !== state.searchToken) return false;
  const item = Array.isArray(res.items) && res.items.length ? res.items[0] : null;
  const candidates = item && Array.isArray(item.candidates) ? item.candidates : [];
  state.results = candidates.map(trackFromSong).filter(t => t.id);
  state.activeTab = 'results'; state.activePlaylistId = null;
  renderAll();
  const note = item && item.note ? String(item.note) : '';
  if (!state.results.length) {
    setStatus('没有找到「' + q + '」的候选' + (res.message ? '：' + res.message : '') + (note ? '；' + note : ''));
    return false;
  }
  setStatus('找到 ' + state.results.length + ' 个候选' + (res.message ? '；' + res.message : '') + (note ? '；' + note : ''));
  return true;
}

function activePlaylist() { return state.playlists.find(p => p.id === state.activePlaylistId) || null; }

async function renamePlaylist() {
  const pl = activePlaylist();
  if (!pl) { setStatus('先在歌单目录里点开一个歌单，再重命名'); return; }
  const input = byId('plPlaylistName'); const name = String((input && input.value) || '').trim();
  if (!name) { setStatus('请先输入新的歌单名称'); return; }
  const r = await rawInvoke('playlist_rename', { id: pl.id, name });
  if (!r.ok) { setStatus('重命名失败：' + r.error); return; }
  if (r.value && r.value.ok === false) { setStatus('重命名未完成：' + (r.value.message || '后端未接受')); return; }
  await refreshPlaylists(); setStatus('已重命名为「' + name + '」');
}

async function deletePlaylist(id) {
  const targetId = id || state.activePlaylistId;
  const pl = state.playlists.find(p => p.id === targetId);
  if (!pl) { setStatus('没有找到要删除的歌单，请刷新后再试'); return; }
  if (typeof window.confirm === 'function' && !window.confirm('确定删除歌单「' + (pl.name || '未命名') + '」吗？歌单里的曲目不会从音乐库删除。')) return;
  const r = await rawInvoke('playlist_delete', { id: pl.id });
  if (!r.ok) { setStatus('删除歌单失败：' + r.error); return; }
  if (r.value && r.value.ok === false) { setStatus('删除歌单未完成：' + (r.value.message || '后端未接受')); return; }
  if (state.collectionDialog && state.collectionDialog.id === pl.id) closeCollectionDialog();
  if (state.activePlaylistId === pl.id) state.activePlaylistId = null;
  await refreshPlaylists(); await refreshStats(); renderAll();
  setStatus('已删除歌单「' + (pl.name || '') + '」');
}

async function addCurrentToPlaylist() {
  const pl = activePlaylist(); const t = currentTrack();
  if (!pl) { setStatus('先在「我的歌单」目录里点开一个歌单'); return; }
  if (!t) { setStatus('先播放一首歌曲，再加入歌单'); return; }
  const r = await rawInvoke('playlist_add_track', { id: pl.id, track: toTrackRef(t) });
  if (!r.ok || (r.value && r.value.ok === false)) { setStatus('加入歌单失败：' + ((r.ok && r.value && r.value.message) || r.error || '后端未接受')); return; }
  await refreshPlaylists(); await refreshStats(); renderAll();
  setStatus('已加入「' + pl.name + '」：' + displayTrack(t));
}

async function removeCurrentFromPlaylist() {
  const pl = activePlaylist(); const t = currentTrack();
  if (!pl) { setStatus('先在「我的歌单」目录里点开一个歌单'); return; }
  if (!t) { setStatus('先播放一首歌曲，再从歌单移除'); return; }
  const r = await rawInvoke('playlist_remove_track', { id: pl.id, trackId: t.id });
  if (!r.ok || (r.value && r.value.ok === false)) { setStatus('移除失败：' + ((r.ok && r.value && r.value.message) || r.error || '后端未接受')); return; }
  await refreshPlaylists(); await refreshStats(); renderAll();
  setStatus('已从「' + pl.name + '」移除：' + displayTrack(t));
}

async function playActivePlaylist() {
  const pl = activePlaylist();
  if (!pl) { setStatus('先在歌单目录里点开一个歌单，再点播放'); return; }
  await refreshPlaylists();
  const current = activePlaylist();
  if (!current || !current.tracks || !current.tracks.length) { setStatus('这个歌单还是空的，先加入歌曲'); return; }
  state.loadToken++;
  audio.pause(); audio.removeAttribute('src'); audio.load();
  state.queue = current.tracks.map(normalizeTrack);
  state.resolved.clear();
  state.phase = 'resolving';
  renderAll();
  const r = await rawInvoke('playlist_to_queue', { id: current.id, start: 0 });
  if (!r.ok) { state.phase = 'error'; setAudioPhase('error'); setOutput('歌单播放失败：' + r.error, 'error'); setStatus('歌单播放失败：' + r.error); return; }
  if (r.value && r.value.ok === false) { state.phase = 'error'; setAudioPhase('error'); setOutput('歌单播放失败：' + (r.value.message || '后端未接受'), 'error'); setStatus('歌单播放失败：' + (r.value.message || '后端未接受')); return; }
  const st = await rawInvoke('player_state');
  if (!st.ok || !st.value) { setStatus('歌单已送入后端，但无法读取队列位置：' + st.error); return; }
  state.currentIndex = typeof st.value.index === 'number' ? st.value.index : 0;
  renderAll();
  await loadAndPlayIndex(state.currentIndex, { syncQueue: false });
}

async function exportPlaylist(format) {
  const pl = activePlaylist();
  if (!pl) { setStatus('先在歌单目录里点开一个歌单，再导出'); return; }
  const cmd = format === 'xspf' ? 'playlist_export_xspf' : 'playlist_export_m3u8';
  const r = await rawInvoke(cmd, { id: pl.id });
  if (!r.ok) { setStatus('导出失败：' + r.error); return; }
  const out = r.value;
  if (!out || typeof out.text !== 'string' || !out.text.trim()) { setStatus('导出失败：后端没有返回歌单文本'); return; }
  state.lastExport = out.text;
  const adv = byId('plPlaylistAdvanced'); if (adv) adv.open = true;
  const ta = byId('plExportOutput');
  if (ta) { ta.hidden = false; ta.value = out.text; ta.scrollTop = 0; }
  setStatus('已导出「' + (out.name || pl.name) + '」为 ' + String(out.format || format).toUpperCase() + '，共 ' + (out.trackCount != null ? out.trackCount : (Array.isArray(pl.tracks) ? pl.tracks.length : 0)) + ' 首；可直接复制文本保存');
}

async function copyExport() {
  const ta = byId('plExportOutput');
  const text = state.lastExport || (ta && ta.value) || '';
  if (!text) { setStatus('还没有导出文本，先点「导出 XSPF」或「导出 M3U8」'); return; }
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) { await navigator.clipboard.writeText(text); setStatus('已复制 ' + text.length + ' 字的歌单导出文本'); return; }
  } catch (e) { /* fall back to textarea selection below */ }
  if (ta) {
    ta.hidden = false; ta.focus(); ta.select();
    let ok = false; try { ok = document.execCommand('copy'); } catch (e) { ok = false; }
    if (ok) { setStatus('已复制歌单导出文本'); return; }
  }
  setStatus('剪贴板不可用：请在导出文本框里手动全选复制');
}

async function importPlaylist(format) {
  const ta = byId('plImportText'); const text = String((ta && ta.value) || '').trim();
  if (!text) { setStatus('请先把 XSPF 或 M3U8 文本粘贴到导入框'); if (ta) ta.focus(); return; }
  const nameInput = byId('plPlaylistName');
  const typedName = String((nameInput && nameInput.value) || '').trim();
  const now = new Date(); const pad = n => String(n).padStart(2, '0');
  const name = typedName || ('导入歌单 ' + (now.getMonth() + 1) + '-' + now.getDate() + ' ' + pad(now.getHours()) + ':' + pad(now.getMinutes()) + ':' + pad(now.getSeconds()));
  const cmd = format === 'xspf' ? 'playlist_import_xspf' : 'playlist_import_m3u8';
  const r = await rawInvoke(cmd, { name, text });
  if (!r.ok) { setStatus('导入 ' + format.toUpperCase() + ' 失败：' + r.error); return; }
  const pl = r.value;
  if (!pl || !pl.id) { setStatus('导入失败：后端没有返回新歌单'); return; }
  if (ta) ta.value = '';
  state.activeTab = 'playlists'; state.activePlaylistId = pl.id;
  if (state.collectionDialog) closeCollectionDialog();
  await refreshPlaylists(); await refreshStats(); renderAll();
  setStatus('已导入为新歌单「' + (pl.name || name) + '」，共 ' + (pl.tracks ? pl.tracks.length : 0) + ' 首');
}

async function syncExplicitMediaControls() {
  const backend = await rawInvoke('player_media_session');
  if (!backend.ok) { setStatus('读取后端媒体会话失败：' + backend.error); return; }
  const browserOk = syncBrowserMediaSession();
  if (browserOk && currentTrack()) {
    setStatus('已把当前歌曲、封面、播放状态与进度同步到 WebView 的浏览器媒体会话；系统媒体键是否接管取决于 WebView/系统。');
  } else if (browserOk) {
    setStatus('浏览器媒体会话已清空：当前没有正在播放的歌曲。');
  } else {
    setStatus('当前 WebView 不提供 navigator.mediaSession；后端媒体会话数据仍已返回：' + (backend.value && backend.value.playbackState || 'none'));
  }
}

async function inspectLibraryReady() {
  const r = await rawInvoke('library_ready');
  if (!r.ok) { setStatus('音乐库自检失败：' + r.error); return; }
  setStatus('音乐库自检：' + ((r.value && r.value.message) || (r.value && r.value.ok ? '可用' : '未就绪')));
  await refreshStats();
}

function showPlayer() {
  const d = byId('downloadView'); const p = byId('playerView');
  if (d) d.hidden = true; if (p) p.hidden = false;
  const settings = byId('dlgSettings'); if (settings) settings.hidden = true;
  window.scrollTo(0, 0);
  refreshLibrary(false).then(() => refreshBackendPosition()).then(snap => {
    if (snap) {
      if (typeof snap.shuffle === 'boolean') { state.shuffle = snap.shuffle; updateRepeatUI(); }
      if (typeof snap.loopStatus === 'string' && REPEAT_LABELS[snap.loopStatus.toLowerCase()]) { state.repeatMode = snap.loopStatus.toLowerCase(); updateRepeatUI(); }
      if (typeof snap.volume === 'number' && !state.muted) { state.volume = Math.max(0, Math.min(1, snap.volume)); if (audio) audio.volume = state.volume; updateVolumeUI(); }
      if (typeof snap.rate === 'number' && snap.rate > 0) { state.rate = snap.rate; if (audio) audio.playbackRate = state.rate; updateRateUI(); }
      if (typeof snap.playbackStatus === 'string') {
        const phaseMap = { Playing: 'playing', Paused: 'paused', Stopped: 'idle' };
        const phase = phaseMap[snap.playbackStatus];
        if (phase && phase !== state.phase && !audio.getAttribute('src')) { state.phase = phase; setPlayStateVisual(phase); }
      }
    }
  }).catch(() => {});
  if (!state.hasLoadedLibrary) setStatus('听歌界面已打开：三角形直接播放、一键播放整队；「我的歌单」可建带封面的歌单，长按心形选收藏夹。');
}

function showDownload() {
  const d = byId('downloadView'); const p = byId('playerView');
  if (p) p.hidden = true; if (d) d.hidden = false;
  window.scrollTo(0, 0);
}

// ===========================================================================
// 整套重做：我的歌单（封面/名称）+ 多收藏夹 + 两个带详情的选择菜单
// 收藏与歌单完全独立：歌单曲目不必是收藏曲目，收藏夹也不影响歌单。
// ===========================================================================

const PICK_MENU_GAP = 8;

function coverOf(value) {
  const v = String(value || '').trim();
  // 用户上传封面由 compressImageFile 存为位图 data URI；外链仍走同源代理与协议白名单。
  if (/^data:image\/(?:png|jpe?g|webp|gif);base64,[a-z0-9+/=]+$/i.test(v)) return v;
  return v ? playableCoverUrl(v) : '';
}

function compressImageFile(file, done) {
  // 用户上传封面：canvas 压到 256px 再转 data URI，随《音乐库.json》落盘；
  // 不做外链托管，不放进 localStorage，避免库文件无限膨胀。
  const reader = new FileReader();
  reader.onerror = () => done('');
  reader.onload = () => {
    const img = new Image();
    img.onerror = () => done('');
    img.onload = () => {
      const scale = Math.min(1, 256 / Math.max(img.naturalWidth || 1, img.naturalHeight || 1));
      const w = Math.max(1, Math.round((img.naturalWidth || 1) * scale));
      const h = Math.max(1, Math.round((img.naturalHeight || 1) * scale));
      try {
        const cv = document.createElement('canvas');
        cv.width = w; cv.height = h;
        cv.getContext('2d').drawImage(img, 0, 0, w, h);
        done(cv.toDataURL('image/jpeg', 0.82));
      } catch (e) { done(''); }
    };
    img.src = String(reader.result || '');
  };
  reader.readAsDataURL(file);
}

function setCoverPreview(el, value, label) {
  if (!el) return;
  el.replaceChildren();
  const src = coverOf(value);
  if (src) {
    const img = document.createElement('img');
    img.alt = '';
    img.src = src;
    el.appendChild(img);
  } else {
    const sp = document.createElement('span');
    sp.textContent = label || '无封面';
    el.appendChild(sp);
  }
}

function menuCard(icon, title, subtitle, badge) {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'sg-pick-item';
  b.setAttribute('role', 'menuitem');
  const im = document.createElement('span');
  im.className = 'sg-pick-cover';
  const src = coverOf(icon);
  if (src) { const i = document.createElement('img'); i.alt = ''; i.src = src; im.appendChild(i); }
  else { const i = document.createElement('span'); i.className = 'sg-pick-cover-fallback'; i.textContent = '♪'; im.appendChild(i); }
  const main = document.createElement('span');
  main.className = 'sg-pick-main';
  const t = document.createElement('span'); t.className = 'sg-pick-title'; t.textContent = title;
  const d = document.createElement('span'); d.className = 'sg-pick-sub'; d.textContent = subtitle;
  main.appendChild(t); main.appendChild(d);
  const bd = document.createElement('span'); bd.className = 'sg-pick-badge'; bd.textContent = badge || '';
  b.appendChild(im); b.appendChild(main); b.appendChild(bd);
  return b;
}

function closePickMenu() {
  ['plAddToPlaylistMenu', 'plFavFolderMenu'].forEach(id => {
    const m = byId(id); if (m) m.hidden = true;
  });
  state.pickMenu = null;
}

function positionPickMenu(menu, anchor) {
  menu.hidden = false;
  const r = anchor && anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : { left: 20, top: 20, bottom: 40, right: 60 };
  const w = menu.offsetWidth || 300, h = menu.offsetHeight || 240;
  let left = Math.min(r.left, window.innerWidth - w - 10);
  let top = r.bottom + PICK_MENU_GAP;
  if (top + h > window.innerHeight - 10) top = Math.max(10, r.top - h - PICK_MENU_GAP);
  menu.style.left = Math.max(10, left) + 'px';
  menu.style.top = Math.max(10, top) + 'px';
}

async function openAddToPlaylistMenu(track, anchor) {
  if (!track || !track.id) { setStatus('先播放或指定一首曲目，再加入歌单'); return; }
  const menu = byId('plAddToPlaylistMenu');
  if (!menu) return;
  closePickMenu();
  const r = await rawInvoke('playlist_list');
  const list = r.ok && Array.isArray(r.value) ? r.value : [];
  menu.replaceChildren();
  const head = document.createElement('div');
  head.className = 'sg-pick-head';
  head.textContent = '加入歌单 · ' + displayTrack(track);
  menu.appendChild(head);
  if (!list.length) {
    const empty = document.createElement('div');
    empty.className = 'sg-pick-empty';
    empty.textContent = '还没有歌单。到「我的歌单」新建一个（可自定义名称与封面）。';
    menu.appendChild(empty);
  } else {
    list.forEach(p => {
      const has = (p.tracks || []).some(t => String(t.id) === track.id);
      const item = menuCard(p.cover, p.name || '（未命名歌单）',
        (p.tracks || []).length + ' 首 · 更新于 ' + fmtDate(p.updated_at || p.updatedAt), has ? '已在其中' : '加入');
      item.dataset.pid = p.id;
      item.disabled = !!has;
      menu.appendChild(item);
    });
  }
  const create = document.createElement('button');
  create.type = 'button'; create.className = 'sg-pick-create';
  create.textContent = '＋ 新建歌单并加入';
  create.dataset.action = 'create';
  menu.appendChild(create);
  state.pickMenu = { which: 'playlist', track };
  positionPickMenu(menu, anchor);
}

async function openFavFolderMenu(track, anchor) {
  if (!track || !track.id) { setStatus('先指定一首曲目，再选择收藏夹'); return; }
  const menu = byId('plFavFolderMenu');
  if (!menu) return;
  closePickMenu();
  const [fl, own] = await Promise.all([
    rawInvoke('collection_folder_list'), rawInvoke('favorite_folders_of', { id: track.id })
  ]);
  const list = fl.ok && Array.isArray(fl.value) ? fl.value : [];
  const mine = new Set(own.ok && Array.isArray(own.value) ? own.value : []);
  menu.replaceChildren();
  const head = document.createElement('div');
  head.className = 'sg-pick-head';
  head.textContent = '选择收藏夹 · ' + displayTrack(track);
  menu.appendChild(head);
  if (!list.length) {
    const empty = document.createElement('div');
    empty.className = 'sg-pick-empty'; empty.textContent = '暂无收藏夹';
    menu.appendChild(empty);
  } else {
    list.forEach(f => {
      const n = f.tracks ? Object.keys(f.tracks).length : 0;
      const has = mine.has(f.id);
      const item = menuCard(f.cover, f.name || '（未命名收藏夹）',
        n + ' 首' + (f.isDefault || f.is_default ? ' · 默认夹' : '') + ' · 更新于 ' + fmtDate(f.updatedAt || f.updated_at),
        has ? '已在此夹' : '加入此夹');
      item.dataset.fid = f.id;
      item.dataset.has = has ? '1' : '';
      menu.appendChild(item);
    });
  }
  const create = document.createElement('button');
  create.type = 'button'; create.className = 'sg-pick-create';
  create.textContent = '＋ 管理收藏夹（我的收藏页）';
  create.dataset.action = 'manage';
  menu.appendChild(create);
  state.pickMenu = { which: 'folder', track };
  positionPickMenu(menu, anchor);
}

async function applyPick(choice) {
  const pm = state.pickMenu;
  if (!pm) return;
  const t = pm.track;
  if (pm.which === 'playlist') {
    let pid = choice.dataset.pid;
    if (choice.dataset.action === 'create') {
      const name = '歌单 ' + fmtDate(Date.now());
      const c = await rawInvoke('playlist_create_with', { name, cover: '' });
      if (!c.ok || !c.value || !c.value.id) { setStatus('新建歌单失败：' + (c.error || '后端未返回')); return; }
      pid = c.value.id;
    }
    if (!pid) return;
    const r = await rawInvoke('playlist_add_track', { id: pid, track: toTrackRef(t) });
    setStatus(r.ok && !(r.value && r.value.ok === false) ? '已加入歌单' : '加入歌单失败：' + ((r.ok && r.value && r.value.message) || r.error || '后端未接受'));
    await Promise.all([refreshPlaylists(), refreshStats()]);
  } else {
    if (choice.dataset.action === 'manage') { await switchTab('favorites'); renderAll(); return; }
    const fid = choice.dataset.fid;
    if (!fid) return;
    const cmd = choice.dataset.has ? 'favorite_remove_from' : 'favorite_add_to';
    const args = choice.dataset.has ? { id: t.id, folderId: fid } : { track: toTrackRef(t), folderId: fid };
    const r = await rawInvoke(cmd, args);
    setStatus(r.ok && !(r.value && r.value.ok === false) ? (choice.dataset.has ? '已从该收藏夹移出' : '已加入该收藏夹') : '操作失败：' + ((r.ok && r.value && r.value.message) || r.error || '后端未接受'));
    await Promise.all([refreshFavorites(), refreshFolders(), refreshStats()]);
    updateCurrentInfo();
  }
  closePickMenu();
}

function toTrackRef(t) {
  return {
    id: t.id, title: t.title, artist: t.artist, album: t.album,
    duration: Number(t.duration) || 0, cover: t.cover || '',
    source: t.source || '', sourceId: t.sourceId || '', url: ''
  };
}

// ===========================================================================
// 详情页（沉浸式 Now Playing）
// 参照：WAI-ARIA APG Dialog(Modal) —— role=dialog / aria-modal / aria-labelledby /
//       Esc 关闭 / 焦点圈定 / 关闭后焦点返回触发器；
//       WAI-ARIA Disclosure —— aria-expanded + aria-controls 控制底部栏折叠；
//       Media Session MediaMetadata + MPRIS Metadata 的字段口径（标题/艺人/专辑/封面/时长）。
// 打开后页面只呈现歌词与元数据，所有传输控制收进底部可折叠控制栏。
// ===========================================================================

const DETAIL_FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), [tabindex]:not([tabindex="-1"])';

function setMeta(id, value) {
  const el = byId(id);
  if (el) el.textContent = String(value == null || value === '' ? '—' : value);
}

function sourceLabelOf(t) {
  const key = t && (t.source || '');
  return key ? String(key) : '未知';
}

function updateDetailMeta() {
  const t = currentTrack();
  const head = byId('plDetailTitle'), sub = byId('plDetailSub'), eyebrow = byId('plDetailEyebrow');
  if (head) head.textContent = t ? (t.title || '（无标题）') : '尚未播放';
  if (sub) sub.textContent = t
    ? [t.artist || '未知歌手', t.album || ''].filter(Boolean).join(' · ')
    : '选择一首歌曲并点「播放」';
  if (eyebrow) eyebrow.textContent = '正在播放 · 详情页';
  setMeta('plMetaArtist', t ? (t.artist || '未知歌手') : '—');
  setMeta('plMetaAlbum', t ? (t.album || '未知专辑') : '—');
  setMeta('plMetaSource', t ? sourceLabelOf(t) : '—');
  setMeta('plMetaDuration', t && Number(t.duration) > 0 ? fmtTime(t.duration) : '未知时长');
  setMeta('plMetaBitrate', t && Number(t.bitrate) > 0 ? Number(t.bitrate) + ' kbps' : '码率未知');
  const resolved = t && state.resolved.get(t.id);
  setMeta('plMetaFormat', resolved && resolved.ext ? String(resolved.ext).toUpperCase() : '未解析');
  setMeta('plMetaFav', t && state.favoriteIds.has(t.id) ? '已收藏（心形可取消）' : '未收藏');
  setMeta('plMetaQueue', state.queue.length
    ? '第 ' + (state.currentIndex + 1) + ' / ' + state.queue.length + ' 首'
    : '队列为空');
  // 封面氛围底：复用封面 URL 做模糊放大，不引入取色库，也不改生成产物。
  const bg = document.querySelector('.pl-detail-bg');
  const img = byId('plDetailCover');
  const cover = t && t.cover ? playableCoverUrl(t.cover) : '';
  if (bg) bg.style.backgroundImage = cover ? 'url("' + cover.replace(/"/g, '%22') + '")' : '';
  if (img) {
    if (cover) { img.src = cover; img.hidden = false; }
    else { img.removeAttribute('src'); img.hidden = true; }
  }
  const fb = byId('plDetailCoverFallback');
  if (fb) fb.hidden = !!cover;
  const st = byId('plDetailState');
  const src = byId('plPlayState');
  if (st && src) st.textContent = src.textContent;
  updateDetailDockInfo();
}

function updateDetailDockInfo() {
  const el = byId('plDetailDockInfo');
  if (!el) return;
  const t = currentTrack();
  const dur = durationForUi();
  const pos = audio ? Math.max(0, Number(audio.currentTime) || 0) : 0;
  el.textContent = (t ? (t.title || '当前曲目') + ' · ' : '') + fmtTime(pos) + ' / ' + fmtTime(dur);
}

function setDetailDockOpen(open) {
  state.detailDockOpen = !!open;
  const dock = byId('plDock'), toggle = byId('plBtnDetailDockToggle');
  if (dock) dock.hidden = !state.detailDockOpen;
  if (toggle) {
    toggle.setAttribute('aria-expanded', state.detailDockOpen ? 'true' : 'false');
    const text = state.detailDockOpen ? '折叠控制栏' : '展开控制栏';
    setIcoLabel(toggle, text);
    const use = toggle.querySelector('use');
    if (use) use.setAttribute('href', state.detailDockOpen ? '#ico-chevron-down' : '#ico-chevron-up');
  }
}

function moveDockIntoDetail() {
  const dock = byId('plDock'), host = byId('plDetailDockHost');
  if (!dock || !host) return;
  state.dockHome = dock.parentNode;
  state.dockNext = dock.nextSibling;
  host.appendChild(dock); // 搬同一节点，既有 addEventListener 绑定不丢
}

function restoreDock() {
  const dock = byId('plDock');
  if (!dock || !state.dockHome) return;
  if (state.dockNext && state.dockNext.parentNode === state.dockHome) state.dockHome.insertBefore(dock, state.dockNext);
  else state.dockHome.appendChild(dock);
  dock.hidden = false;
  state.dockHome = null; state.dockNext = null;
}

function openDetailPage(trigger) {
  const page = byId('plDetailPage');
  if (!page || state.detailOpen) return;
  state.detailTrigger = trigger || document.activeElement;
  state.detailOpen = true;
  closePickMenu();
  const settings = byId('dlgSettings'); if (settings) settings.hidden = true;
  moveDockIntoDetail();
  setDetailDockOpen(false); // 默认折叠：进入后只看到歌词与元数据
  page.hidden = false;
  page.setAttribute('aria-modal', 'true');
  document.body.classList.add('pl-detail-active');
  updateDetailMeta();
  const close = byId('plBtnCloseDetail');
  if (close) close.focus();
}

function closeDetailPage() {
  const page = byId('plDetailPage');
  if (!page || !state.detailOpen) return;
  state.detailOpen = false;
  page.hidden = true;
  page.setAttribute('aria-modal', 'false');
  document.body.classList.remove('pl-detail-active');
  restoreDock();
  // 复位主视图滚动：否则底层被带偏后退出，页面停在中段，顶部搜索框不可见/不可点。
  resetMainScrollTop();
  const back = state.detailTrigger && state.detailTrigger.isConnected ? state.detailTrigger : byId('plBtnOpenDetail');
  if (back) back.focus();
  state.detailTrigger = null;
}

function trapDetailFocus(e) {
  if (!state.detailOpen || e.key !== 'Tab') return;
  const page = byId('plDetailPage');
  // 防御：对话框被 CSS 隐藏（其他视图/窗口形态）时不得继续圈焦点，也不得继续声明模态。
  // APG：aria-modal 本身不改变行为，隐藏的模态会把键盘与读屏用户锁进不存在的层。
  if (!page || page.hidden || page.getAttribute('aria-modal') !== 'true') return;
  if (typeof window.getComputedStyle === 'function' && window.getComputedStyle(page).display === 'none') return;
  const list = [...page.querySelectorAll(DETAIL_FOCUSABLE)]
    .filter(el => !el.hidden && !el.disabled && el.getAttribute('aria-hidden') !== 'true');
  if (!list.length) return;
  const first = list[0], last = list[list.length - 1];
  if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  else if (!page.contains(document.activeElement)) { e.preventDefault(); first.focus(); }
}

// 按住计时 500ms 判定为长按；事件委托到 document，列表重渲染后不丢监听。
// 触发后抑制紧随的 click，避免「选夹弹窗」与「单击进默认夹」同时发生。
function favButtonOf(target) {
  const el = target && target.closest ? target.closest('.pl-row-fav, #plBtnFavToggle') : null;
  if (!el) return null;
  const t = el.id === 'plBtnFavToggle'
    ? currentTrack()
    : (currentListTracks().find(x => x.id === el.dataset.id) || null);
  return t ? { el, track: t } : null;
}

function cancelLongPress() {
  if (state.pressTimer) { clearTimeout(state.pressTimer); state.pressTimer = 0; }
}

function installLongPress() {
  document.addEventListener('pointerdown', e => {
    if (e.button !== undefined && e.button !== 0) return;
    cancelLongPress();
    const found = favButtonOf(e.target);
    if (!found) return;
    state.pressTimer = setTimeout(() => {
      state.pressTimer = 0;
      state.suppressFavClick = true;
      openFavFolderMenu(found.track, found.el);
    }, 500);
  });
  ['pointerup', 'pointercancel'].forEach(ev => document.addEventListener(ev, cancelLongPress));
  document.addEventListener('click', e => {
    if (!state.suppressFavClick) return;
    if (favButtonOf(e.target)) {
      state.suppressFavClick = false;
      e.preventDefault(); e.stopPropagation();
    }
  }, true);
}

async function refreshFolders() {
  const r = await rawInvoke('collection_folder_list');
  if (!r.ok || !Array.isArray(r.value)) { setStatus('读取收藏夹失败：' + (r.error || '返回格式无效')); return false; }
  state.folders = r.value;
  if (state.activeFolderId && !state.folders.some(f => f.id === state.activeFolderId)) state.activeFolderId = null;
  renderFolderGrid();
  return true;
}

function firstTrackCover(holder) {
  const raw = holder && holder.tracks;
  const list = Array.isArray(raw) ? raw : (raw && typeof raw === 'object' ? Object.values(raw) : []);
  for (const item of list) {
    const t = item && item.track ? item.track : item;
    const src = coverOf(t && t.cover);
    if (src) return src;
  }
  return '';
}

// 自定义封面优先；没设置时歌单/收藏夹都回退到第一首歌的封面，仍没有才显示音符占位。
function collectionCover(holder) {
  return coverOf(holder && holder.cover) || firstTrackCover(holder);
}

function renderFolderGrid() {
  const grid = byId('plFolderGrid');
  if (!grid) return;
  const count = byId('plFolderCount');
  if (count) count.textContent = state.folders.length ? '共 ' + state.folders.length + ' 个收藏夹' : '';
  grid.replaceChildren();
  if (!state.folders.length) {
    grid.appendChild(emptyHint('还没有收藏夹，点右上角 ＋ 新建一个。'));
    return;
  }
  state.folders.forEach(f => {
    const n = f.tracks ? Object.keys(f.tracks).length : 0;
    const card = document.createElement('button');
    card.type = 'button';
    card.className = 'pl-folder-card' + (f.id === state.activeFolderId ? ' is-active' : '');
    card.dataset.folder = f.id;
    card.title = '单击选中，右键可重命名、换封面或删除';
    const im = document.createElement('span'); im.className = 'pl-folder-cover';
    const src = collectionCover(f);
    if (src) { const i = document.createElement('img'); i.alt = ''; i.src = src; im.appendChild(i); }
    else { im.textContent = '♪'; }
    const main = document.createElement('span'); main.className = 'pl-folder-main';
    const name = document.createElement('span'); name.className = 'pl-folder-name';
    name.textContent = (f.name || '（未命名）') + (f.isDefault || f.is_default ? ' · 默认' : '');
    const sub = document.createElement('span'); sub.className = 'pl-folder-sub';
    sub.textContent = n + ' 首 · ' + fmtDate(f.updatedAt || f.updated_at);
    main.appendChild(name); main.appendChild(sub);
    card.appendChild(im); card.appendChild(main);
    grid.appendChild(card);
  });
}

function renderMyPlaylists() {
  const grid = byId('plMyPlaylists');
  if (!grid) return;
  const count = byId('plPlaylistCount');
  if (count) count.textContent = state.playlists.length ? '共 ' + state.playlists.length + ' 个歌单' : '';
  grid.replaceChildren();
  if (!state.playlists.length) {
    grid.appendChild(emptyHint('还没有歌单，点右上角 ＋ 新建一个。'));
    return;
  }
  state.playlists.forEach(p => {
    const card = document.createElement('button');
    card.type = 'button';
    card.className = 'pl-folder-card' + (p.id === state.activePlaylistId ? ' is-active' : '');
    card.dataset.playlist = p.id;
    card.title = '单击打开歌单，右键可重命名、换封面、导出或删除';
    const im = document.createElement('span'); im.className = 'pl-folder-cover';
    const src = collectionCover(p);
    if (src) { const i = document.createElement('img'); i.alt = ''; i.src = src; im.appendChild(i); }
    else { im.textContent = '♪'; }
    const main = document.createElement('span'); main.className = 'pl-folder-main';
    const name = document.createElement('span'); name.className = 'pl-folder-name'; name.textContent = p.name || '（未命名）';
    const sub = document.createElement('span'); sub.className = 'pl-folder-sub';
    sub.textContent = (Array.isArray(p.tracks) ? p.tracks.length : 0) + ' 首 · ' + fmtDate(p.updated_at || p.updatedAt);
    main.appendChild(name); main.appendChild(sub);
    card.appendChild(im); card.appendChild(main);
    grid.appendChild(card);
  });
}

async function applyPlaylistCover(cover) {
  if (!state.collectionDialog || state.collectionDialog.mode.startsWith('folder')) return false;
  state.playlistCoverDraft = cover || '';
  setCoverPreview(byId('plPlaylistCoverPreview'), state.playlistCoverDraft, '无封面');
  setStatus(state.playlistCoverDraft ? '封面已选好，点保存后生效' : '已清除自定义封面，保存后改为显示第一首歌的封面');
  return true;
}

async function applyFolderCover(cover) {
  if (!state.collectionDialog || !state.collectionDialog.mode.startsWith('folder')) return false;
  state.folderCoverDraft = cover || '';
  setCoverPreview(byId('plFolderCoverPreview'), state.folderCoverDraft, '无封面');
  setStatus(state.folderCoverDraft ? '封面已选好，点保存后生效' : '已清除自定义封面，保存后改为显示第一首歌的封面');
  return true;
}

const COLLECTION_TITLES = {
  'playlist-create': ['新建歌单', '创建歌单'], 'playlist-edit': ['编辑歌单', '保存修改'],
  'folder-create': ['新建收藏夹', '创建收藏夹'], 'folder-edit': ['编辑收藏夹', '保存修改']
};

function openCollectionDialog(mode, opts = {}) {
  const dlg = byId('plCollectionDlg');
  if (!dlg || !COLLECTION_TITLES[mode]) return;
  const isFolder = mode.startsWith('folder');
  const editing = mode.endsWith('-edit');
  let target = null;
  if (editing) {
    const id = opts.id || (isFolder ? state.activeFolderId : state.activePlaylistId);
    target = isFolder ? state.folders.find(f => f.id === id) : state.playlists.find(p => p.id === id);
    if (!target) { setStatus(isFolder ? '没有找到要编辑的收藏夹，请刷新后再试' : '没有找到要编辑的歌单，请刷新后再试'); return; }
  }
  closeCollectionContextMenu();
  state.collectionDialog = { mode, id: target ? target.id : null, returnFocus: opts.trigger || document.activeElement };
  const titleText = COLLECTION_TITLES[mode];
  const title = byId('plCollectionTitle'); if (title) title.textContent = titleText[0];
  const save = byId('plBtnSaveCollection'); if (save) { save.textContent = titleText[1]; save.disabled = false; }
  const playlistForm = byId('plPlaylistForm'), folderForm = byId('plFolderForm');
  if (playlistForm) playlistForm.hidden = isFolder;
  if (folderForm) folderForm.hidden = !isFolder;
  for (const id of ['plBtnRenamePlaylist', 'plBtnDeletePlaylist']) { const b = byId(id); if (b) b.hidden = !target; }
  const adv = byId('plPlaylistAdvanced'); if (adv) adv.open = !!opts.openImport;
  const out = byId('plExportOutput'); if (out) { out.hidden = true; out.value = ''; }
  if (isFolder) {
    if (target) state.activeFolderId = target.id;
    state.folderCoverDraft = target ? String(target.cover || '') : String(opts.cover || '');
    const input = byId('plFolderName'); if (input) input.value = target ? (target.name || '') : (opts.name || '');
    setCoverPreview(byId('plFolderCoverPreview'), state.folderCoverDraft, '无封面');
  } else {
    if (target) state.activePlaylistId = target.id;
    state.playlistCoverDraft = target ? String(target.cover || '') : String(opts.cover || '');
    const input = byId('plPlaylistName'); if (input) input.value = target ? (target.name || '') : (opts.name || '');
    setCoverPreview(byId('plPlaylistCoverPreview'), state.playlistCoverDraft, '无封面');
  }
  dlg.hidden = false;
  if (target) renderAll();
  window.setTimeout(() => {
    if (!state.collectionDialog) return;
    const targetEl = opts.openImport ? byId('plImportText') : byId(isFolder ? 'plFolderName' : 'plPlaylistName');
    if (targetEl) { targetEl.focus({ preventScroll: true }); if (!opts.openImport && targetEl.select) targetEl.select(); }
  }, 0);
}

function closeCollectionDialog() {
  const dlg = byId('plCollectionDlg');
  if (!dlg || dlg.hidden) return;
  const ctx = state.collectionDialog;
  dlg.hidden = true;
  state.collectionDialog = null;
  state.playlistCoverDraft = '';
  state.folderCoverDraft = '';
  for (const id of ['plPlaylistCoverFile', 'plFolderCoverFile']) { const f = byId(id); if (f) f.value = ''; }
  const out = byId('plExportOutput'); if (out) { out.hidden = true; out.value = ''; }
  const imp = byId('plImportText'); if (imp) imp.value = '';
  const adv = byId('plPlaylistAdvanced'); if (adv) adv.open = false;
  setCoverPreview(byId('plPlaylistCoverPreview'), '', '无封面');
  setCoverPreview(byId('plFolderCoverPreview'), '', '无封面');
  if (ctx && ctx.returnFocus && ctx.returnFocus.isConnected) ctx.returnFocus.focus({ preventScroll: true });
}

function handleCollectionDialogKey(e) {
  if (e.key === 'Escape') {
    e.preventDefault(); e.stopPropagation();
    closeCollectionDialog();
    return;
  }
  if (e.key !== 'Tab') return;
  const dlg = byId('plCollectionDlg');
  if (!dlg) return;
  const nodes = Array.from(dlg.querySelectorAll('button:not([disabled]):not([hidden]), input:not([disabled]):not([type="file"]):not([type="hidden"]), textarea:not([disabled]), summary'))
    .filter(el => el.getClientRects().length > 0);
  if (!nodes.length) return;
  const first = nodes[0], last = nodes[nodes.length - 1];
  if (e.shiftKey && (document.activeElement === first || !dlg.contains(document.activeElement))) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && (document.activeElement === last || !dlg.contains(document.activeElement))) { e.preventDefault(); first.focus(); }
}

async function saveCollectionDialog() {
  const ctx = state.collectionDialog;
  if (!ctx) return;
  const isFolder = ctx.mode.startsWith('folder');
  const editing = ctx.mode.endsWith('-edit');
  const input = byId(isFolder ? 'plFolderName' : 'plPlaylistName');
  const name = String((input && input.value) || '').trim();
  if (!name) { setStatus(isFolder ? '请先填写收藏夹名称' : '请先填写歌单名称'); if (input) input.focus(); return; }
  const save = byId('plBtnSaveCollection');
  if (save && save.disabled) return;
  if (save) save.disabled = true;
  const accept = r => r.ok && !(r.value && r.value.ok === false);
  const why = r => (r.ok && r.value && r.value.message) || r.error || '后端未接受';
  try {
    if (isFolder) {
      const cover = state.folderCoverDraft || '';
      if (editing) {
        const old = String((state.folders.find(f => f.id === ctx.id) || {}).cover || '');
        const r = await rawInvoke('collection_folder_rename', { id: ctx.id, name });
        if (!accept(r)) { setStatus('保存收藏夹名称失败：' + why(r)); return; }
        if (cover !== old) {
          const rc = await rawInvoke('collection_folder_set_cover', { id: ctx.id, cover });
          if (!accept(rc)) { await refreshFolders(); setStatus('名称已保存，但封面更新失败：' + why(rc)); return; }
        }
        state.activeFolderId = ctx.id;
        closeCollectionDialog();
        await refreshFolders(); renderAll();
        setStatus('已保存收藏夹「' + name + '」');
      } else {
        const r = await rawInvoke('collection_folder_create', { name, cover: '' });
        if (!r.ok || !r.value || !r.value.id) { setStatus('新建收藏夹失败：' + (r.error || r.value && r.value.message || '后端未返回')); return; }
        const id = r.value.id;
        let coverFailed = '';
        if (cover) {
          const rc = await rawInvoke('collection_folder_set_cover', { id, cover });
          if (!accept(rc)) coverFailed = why(rc);
        }
        state.activeFolderId = id; state.activeTab = 'favorites';
        closeCollectionDialog();
        await Promise.all([refreshFolders(), refreshStats()]); renderAll();
        setStatus(coverFailed ? '已新建收藏夹「' + (r.value.name || name) + '」，但封面设置失败：' + coverFailed : '已新建收藏夹「' + (r.value.name || name) + '」');
      }
      return;
    }
    const cover = state.playlistCoverDraft || '';
    if (editing) {
      const old = String((state.playlists.find(p => p.id === ctx.id) || {}).cover || '');
      const r = await rawInvoke('playlist_rename', { id: ctx.id, name });
      if (!accept(r)) { setStatus('保存歌单名称失败：' + why(r)); return; }
      if (cover !== old) {
        const rc = await rawInvoke('playlist_set_cover', { id: ctx.id, cover });
        if (!accept(rc)) { await refreshPlaylists(); setStatus('名称已保存，但封面更新失败：' + why(rc)); return; }
      }
      state.activePlaylistId = ctx.id; state.activeTab = 'playlists';
      closeCollectionDialog();
      await Promise.all([refreshPlaylists(), refreshStats()]); renderAll();
      setStatus('已保存歌单「' + name + '」');
    } else {
      const r = await rawInvoke('playlist_create_with', { name, cover });
      if (!r.ok || !r.value || !r.value.id) { setStatus('新建歌单失败：' + (r.error || '后端未返回')); return; }
      state.activePlaylistId = r.value.id; state.activeTab = 'playlists';
      closeCollectionDialog();
      await Promise.all([refreshPlaylists(), refreshStats()]); renderAll();
      setStatus('已新建歌单「' + (r.value.name || name) + '」');
    }
  } finally {
    if (save) save.disabled = false;
  }
}

function createPlaylistWithCover() { openCollectionDialog('playlist-create'); }

function createFolder() { openCollectionDialog('folder-create'); }

async function openPlaylistById(id) {
  const r = await rawInvoke('playlist_detail', { id });
  if (!r.ok || !r.value) { setStatus('读取歌单详情失败：' + (r.error || '后端未返回歌单')); return false; }
  const pl = { ...r.value, tracks: Array.isArray(r.value.tracks) ? r.value.tracks.map(normalizeTrack) : [] };
  const idx = state.playlists.findIndex(p => p.id === id);
  if (idx >= 0) state.playlists[idx] = pl; else state.playlists.push(pl);
  state.activePlaylistId = id;
  const input = byId('plPlaylistName'); if (input) input.value = pl.name || '';
  renderAll();
  setStatus('已打开歌单「' + (pl.name || '') + '」，点曲目右侧三角形即可播放。');
  return true;
}

async function deleteFolderById(id) {
  const f = state.folders.find(x => x.id === id);
  if (!f) { setStatus('没有找到要删除的收藏夹，请刷新后再试'); return; }
  if (f.isDefault || f.is_default) { setStatus('默认收藏夹不可删除'); return; }
  if (typeof window.confirm === 'function' && !window.confirm('确定删除收藏夹「' + (f.name || '未命名') + '」吗？')) return;
  const r = await rawInvoke('collection_folder_delete', { id });
  if (!r.ok || (r.value && r.value.ok === false)) {
    setStatus('删除收藏夹失败：' + ((r.ok && r.value && r.value.message) || r.error || '后端未接受'));
    return;
  }
  if (state.activeFolderId === id) state.activeFolderId = null;
  if (state.collectionDialog && state.collectionDialog.id === id) closeCollectionDialog();
  await Promise.all([refreshFavorites(), refreshFolders(), refreshStats()]); renderAll();
  setStatus('已删除收藏夹「' + (f.name || '') + '」');
}

let plContextMenu = null;

function closeCollectionContextMenu() {
  if (!plContextMenu) return;
  plContextMenu.remove();
  plContextMenu = null;
  document.removeEventListener('pointerdown', plContextMenuOutside, true);
  document.removeEventListener('keydown', plContextMenuKey, true);
  window.removeEventListener('blur', closeCollectionContextMenu);
  window.removeEventListener('resize', closeCollectionContextMenu);
}

function plContextMenuOutside(e) {
  if (plContextMenu && !plContextMenu.contains(e.target)) closeCollectionContextMenu();
}

function plContextMenuKey(e) {
  if (!plContextMenu) return;
  if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeCollectionContextMenu(); return; }
  if (e.key === 'Tab') { closeCollectionContextMenu(); return; }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
  const items = Array.from(plContextMenu.querySelectorAll('.sg-context-item:not(:disabled)'));
  if (!items.length) return;
  e.preventDefault();
  const cur = items.indexOf(document.activeElement);
  let next;
  if (e.key === 'Home') next = 0;
  else if (e.key === 'End') next = items.length - 1;
  else if (e.key === 'ArrowDown') next = cur < 0 ? 0 : (cur + 1) % items.length;
  else next = cur <= 0 ? items.length - 1 : cur - 1;
  items[next].focus({ preventScroll: true });
}

function openCollectionContextMenu(entries, x, y, trigger) {
  closeCollectionContextMenu();
  if (!entries || !entries.length) return;
  const menu = document.createElement('div');
  menu.className = 'sg-context-menu pl-collection-menu';
  menu.setAttribute('role', 'menu');
  menu.tabIndex = -1;
  entries.forEach(en => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'sg-context-item' + (en.danger ? ' pl-context-danger' : '');
    b.setAttribute('role', 'menuitem');
    b.textContent = en.label;
    if (en.disabled) b.disabled = true;
    b.addEventListener('click', ev => {
      ev.preventDefault(); ev.stopPropagation();
      if (b.disabled) return;
      closeCollectionContextMenu();
      if (en.action) Promise.resolve().then(en.action).catch(err => setStatus('操作失败：' + ((err && err.message) || err)));
    });
    menu.appendChild(b);
  });
  document.body.appendChild(menu);
  const rect = menu.getBoundingClientRect();
  const vw = document.documentElement.clientWidth || window.innerWidth;
  const vh = document.documentElement.clientHeight || window.innerHeight;
  let px = x, py = y;
  if (!px && !py && trigger && trigger.getBoundingClientRect) {
    const tr = trigger.getBoundingClientRect(); px = tr.left + 18; py = tr.top + Math.min(tr.height, 36);
  }
  menu.style.left = Math.max(8, Math.min(px || 0, vw - rect.width - 8)) + 'px';
  menu.style.top = Math.max(8, Math.min(py || 0, vh - rect.height - 8)) + 'px';
  plContextMenu = menu;
  document.addEventListener('pointerdown', plContextMenuOutside, true);
  document.addEventListener('keydown', plContextMenuKey, true);
  window.addEventListener('blur', closeCollectionContextMenu);
  window.addEventListener('resize', closeCollectionContextMenu);
  const first = menu.querySelector('.sg-context-item:not(:disabled)');
  if (first) first.focus({ preventScroll: true });
}

function openPlaylistContextMenu(id, x, y, trigger) {
  const p = state.playlists.find(item => item.id === id);
  if (!p) return;
  const edit = () => openCollectionDialog('playlist-edit', { id, trigger });
  openCollectionContextMenu([
    { label: '打开歌单', action: () => openPlaylistById(id) },
    { label: '播放这个歌单', action: async () => { state.activePlaylistId = id; renderAll(); await playActivePlaylist(); } },
    { label: '重命名', action: edit },
    { label: '更换封面…', action: edit },
    { label: '导出为 XSPF', action: async () => { openCollectionDialog('playlist-edit', { id, trigger }); await exportPlaylist('xspf'); } },
    { label: '导出为 M3U8', action: async () => { openCollectionDialog('playlist-edit', { id, trigger }); await exportPlaylist('m3u8'); } },
    { label: '删除歌单', danger: true, action: () => deletePlaylist(id) }
  ], x, y, trigger);
}

function openFolderContextMenu(id, x, y, trigger) {
  const f = state.folders.find(item => item.id === id);
  if (!f) return;
  const isDefault = !!(f.isDefault || f.is_default);
  const edit = () => openCollectionDialog('folder-edit', { id, trigger });
  openCollectionContextMenu([
    { label: '选中此收藏夹', action: () => {
      state.activeFolderId = id; renderFolderGrid();
      setStatus('已选中收藏夹「' + (f.name || '') + '」；要调整曲目归属，可长按歌曲的红心按钮。');
    } },
    { label: '重命名', action: edit },
    { label: '更换封面…', action: edit },
    { label: isDefault ? '默认收藏夹不可删除' : '删除收藏夹', danger: !isDefault, disabled: isDefault, action: () => deleteFolderById(id) }
  ], x, y, trigger);
}

function openCollectionNavMenu(which, x, y, trigger) {
  const playlists = which === 'playlists';
  openCollectionContextMenu([
    { label: playlists ? '新建歌单…' : '新建收藏夹…', action: () => openCollectionDialog(playlists ? 'playlist-create' : 'folder-create', { trigger }) },
    ...(playlists ? [{ label: '导入歌单文本…', action: () => openCollectionDialog('playlist-create', { trigger, openImport: true }) }] : []),
    { label: playlists ? '刷新歌单' : '刷新收藏夹', action: async () => {
      if (playlists) { if (await refreshPlaylists() && await refreshStats()) setStatus('歌单已刷新，共 ' + state.playlists.length + ' 个'); }
      else if (await refreshFolders()) setStatus('收藏夹已刷新，共 ' + state.folders.length + ' 个');
    } }
  ], x, y, trigger);
}

// 条目级下载：复用既有 picks 精确下载通道（后端按 id 命名空间反解音源），
// 不新开命令、不改下载流程；缺字段如实留空/0，不伪造。
function toSongDto(t) {
  return {
    id: t.id, name: t.title, artist: t.artist, album: t.album,
    duration: Number(t.duration) || 0, size: 0, bitrate: Number(t.bitrate) || 0,
    cover: t.cover || '', link: '', extra: {},
    source: { platform: t.source || '', canonical_url: '', source_id: t.sourceId || '', fetched_at: '' },
    play: 0, videos: 0, tags: '', from_music: true
  };
}

function sourceOptionsForDownload() {
  const out = { bili: !!state.sourceEnabled.bilibili, netease: !!state.sourceEnabled.netease };
  SOURCE_KEYS.filter(k => k !== 'bilibili' && k !== 'netease').forEach(k => { out[k] = !!state.sourceEnabled[k]; });
  return out;
}

async function downloadTrack(track) {
  if (!track || !track.id) { setStatus('这首歌缺少标识，无法下载'); return; }
  const input = displayTrack(track);
  const outEl = byId('outDir');
  const outDir = outEl && outEl.value ? outEl.value : null;
  setStatus('正在下载「' + input + '」…');
  const r = await rawInvoke('start_download', {
    songs: [input], outDir,
    options: { sources: sourceOptionsForDownload(), biliMusic: true },
    picks: [{ input, song: toSongDto(track) }]
  });
  if (!r.ok) { setStatus('下载失败：' + r.error); return; }
  const items = r.value && Array.isArray(r.value.items) ? r.value.items : [];
  const ok = items.some(it => it && it.ok === true);
  const why = items.length && !ok ? ((items[0].error || (items[0].notes || []).join('；')) || '后端未给出原因') : '';
  setStatus(ok ? '已下载《' + input + '》' : '下载未完成：' + (why || '后端未返回结果'));
}

async function downloadTrackById(id) {
  const t = currentListTracks().find(x => x.id === id);
  if (!t) { setStatus('列表里已找不到这首歌'); return; }
  await downloadTrack(t);
}

// 「一键播放」：把当前列表的全部候选项整队送进播放队列，从第 1 首开始。
// 生效范围按需求限定为前三个列表（搜索结果 / 播放队列 / 我的收藏）；
// 自建歌单有独立的「播放选中歌单」入口，不在此重复实现。
const PLAY_ALL_TABS = ['results', 'queue', 'favorites'];
function playAllInCurrentList() {
  if (!PLAY_ALL_TABS.includes(state.activeTab)) {
    setStatus('一键播放仅在搜索结果、播放队列、我的收藏中生效');
    return;
  }
  const rows = currentListTracks();
  if (!rows.length) { setStatus('当前列表没有可播放的曲目'); return; }
  setStatus('一键播放：正在载入当前列表的 ' + rows.length + ' 首曲目…');
  return startQueue(rows.slice(), 0);
}

async function playTrackFromList(id) {
  const rows = currentListTracks();
  const index = rows.findIndex(t => t.id === id);
  if (index < 0) { setStatus('列表里已找不到这首歌，请刷新列表后重试'); return false; }
  if (state.activeTab === 'favorites') {
    state.queue = rows.map(t => normalizeTrack({ ...t, url: '' }));
    state.currentIndex = index;
    return await startQueue(state.queue, index);
  }
  return await startQueue(rows.slice(), index);
}

async function playSongFromDownload(song) {
  if (!song || typeof song !== 'object') { setStatus('缺少可播放的歌曲信息'); return false; }
  const track = normalizeTrack(trackFromSong(song));
  if (!track.id || !track.title) { setStatus('这首歌曲缺少有效标识或标题，无法播放'); return false; }
  showPlayer();
  setStatus('正在切换到听歌界面并播放：' + displayTrack(track));
  return await startQueue([track], 0);
}

function wireAudio(el) {
  audio = el || byId('plAudio');
  if (!audio) throw new Error('缺少 #plAudio 音频输出节点');
  audio.addEventListener('playing', () => {
    state.phase = 'playing'; setPlayStateVisual('playing');
    state.playStartedAt = Date.now();
    if (state.audioCtx && state.audioCtx.state === 'suspended') state.audioCtx.resume().catch(() => {});
    setOutput('正在输出音频：WebView 媒体引擎已开始播放', 'playing');
    state.progressSyncAt = Date.now(); syncPositionToBackend(); syncBrowserMediaSession(); renderList();
  });
  audio.addEventListener('waiting', () => { if (state.phase === 'playing') setOutput('音频缓冲中，正在等待媒体数据…', 'busy'); });
  audio.addEventListener('pause', () => {
    if (state.phase === 'playing') { recordPlayedSeconds(); state.phase = 'paused'; setPlayStateVisual('paused'); setOutput('已暂停；已保留当前播放位置', ''); }
    syncBrowserMediaSession(); // 系统媒体 UI 的 playbackState 必须随暂停同步，不能停在 playing
  });
  audio.addEventListener('ended', () => {
    recordPlayedSeconds();
    state.phase = 'ended'; setPlayStateVisual('ended');
    setOutput('本首已播放结束，正在按循环模式切换下一首…', 'busy');
    syncBrowserMediaSession();
    if (state.sleepAtEnd) {
      state.sleepAtEnd = false;
      setComboboxValue('plSleepTimer', '0');
      updateSleepNote();
      setStatus('定时关闭：播完本曲已暂停');
      return;
    }
    advanceAfterEnded();
  });
  audio.addEventListener('error', () => {
    if (!audio.getAttribute('src')) return;
    if (state.phase === 'idle' || state.phase === 'paused') return;
    state.phase = 'error'; setPlayStateVisual('error');
    const reason = mediaErrorText(audio.error);
    const cur = currentTrack(); if (cur) state.resolved.delete(cur.id);
    setOutput('音频输出失败：' + reason + '。可点「播放」重试（会重新解析直链）。', 'error');
    setStatus('播放受阻：' + displayTrack(cur || { title: '当前歌曲' }) + ' — ' + reason);
    rawInvoke('player_pause');
    syncBrowserMediaSession();
  });
  audio.addEventListener('loadedmetadata', () => { updateAudioMeta(state.resolved.get(currentTrack() ? currentTrack().id : '')); updateTimeline(); updateMediaSessionPosition(); });
  audio.addEventListener('durationchange', () => { updateTimeline(); updateMediaSessionPosition(); });
  audio.addEventListener('seeked', updateMediaSessionPosition);
  audio.addEventListener('timeupdate', () => {
    updateTimeline();
    updateLyricHighlight(audio.currentTime);
    maybePrefetchNext();
    if (state.phase === 'playing' && Date.now() - state.progressSyncAt >= 1000) {
      state.progressSyncAt = Date.now(); syncPositionToBackend(); updateMediaSessionPosition();
    }
  });
  audio.addEventListener('ratechange', () => {
    if (Math.abs(audio.playbackRate - state.rate) > 0.001) audio.playbackRate = state.rate;
    updateMediaSessionPosition();
  });
  audio.addEventListener('volumechange', () => { if (audio.volume !== state.volume || audio.muted !== state.muted) { audio.volume = state.volume; audio.muted = state.muted; } });
}

function buildSourceChips() {
  const box = byId('plSourceChips'); if (!box) return;
  box.replaceChildren();
  SOURCE_KEYS.forEach(key => {
    const b = document.createElement('button');
    b.type = 'button'; b.className = 'sg-qopt pl-source on'; b.dataset.source = key;
    b.textContent = SOURCE_LABELS[key] || key;
    b.title = '点击勾选或取消：' + (SOURCE_LABELS[key] || key) + '源';
    b.setAttribute('aria-pressed', 'true');
    b.addEventListener('click', () => {
      state.sourceEnabled[key] = !state.sourceEnabled[key];
      b.classList.toggle('on', state.sourceEnabled[key]); b.setAttribute('aria-pressed', state.sourceEnabled[key] ? 'true' : 'false');
    });
    box.appendChild(b);
  });
}

/** WAI-ARIA APG Select-Only Combobox：原生 select 弹层由 OS 渲染，材质无法统一。
 *  键盘：Enter/Space/↓ 展开、↑↓ 移动 active、Enter 选中、Esc 关闭并焦点返回。
 *  选中派发 sg-combobox-change（detail: {id, value, label}），不引入新命令。 */
function setComboboxValue(id, value) {
  const btn = byId(id); if (!btn || btn.dataset.value === String(value)) return;
  const list = byId(id + 'List');
  if (!list) return;
  const opt = [...list.querySelectorAll('[role="option"]')].find(x => x.dataset.value === String(value));
  if (!opt) return;
  btn.dataset.value = String(value);
  const label = btn.querySelector('.sg-combobox-value');
  if (label) label.textContent = opt.textContent.trim();
  list.querySelectorAll('[role="option"]').forEach(x => x.setAttribute('aria-selected', x === opt ? 'true' : 'false'));
}

function closeCombobox(box, focusBack) {
  const btn = box && box.querySelector('.sg-combobox-btn');
  const list = box && box.querySelector('.sg-combobox-list');
  if (!btn || !list) return;
  btn.setAttribute('aria-expanded', 'false');
  btn.removeAttribute('aria-activedescendant');
  list.hidden = true;
  list.querySelectorAll('.is-active').forEach(x => x.classList.remove('is-active'));
  if (focusBack) btn.focus();
}

function openCombobox(box) {
  document.querySelectorAll('.sg-combobox').forEach(x => { if (x !== box) closeCombobox(x, false); });
  const btn = box.querySelector('.sg-combobox-btn'), list = box.querySelector('.sg-combobox-list');
  if (!btn || !list) return;
  list.hidden = false;
  btn.setAttribute('aria-expanded', 'true');
  const cur = [...list.querySelectorAll('[role="option"]')].find(x => x.getAttribute('aria-selected') === 'true')
    || list.querySelector('[role="option"]');
  if (cur) { cur.classList.add('is-active'); btn.setAttribute('aria-activedescendant', cur.id || ''); }
  if (cur && !cur.id) btn.removeAttribute('aria-activedescendant'); // 无 id 时不谎报 activedescendant
}

function pickCombobox(box, opt) {
  if (!box || !opt) return;
  const btn = box.querySelector('.sg-combobox-btn');
  if (!btn) return;
  const id = btn.id, value = opt.dataset.value, label = opt.textContent.trim();
  setComboboxValue(id, value);
  closeCombobox(box, true);
  document.dispatchEvent(new CustomEvent('sg-combobox-change', { detail: { id, value, label } }));
}

function initComboboxes() {
  document.querySelectorAll('.sg-combobox').forEach(box => {
    const btn = box.querySelector('.sg-combobox-btn'), list = box.querySelector('.sg-combobox-list');
    if (!btn || !list) return;
    btn.addEventListener('click', () => {
      if (btn.getAttribute('aria-expanded') === 'true') closeCombobox(box, false);
      else openCombobox(box);
    });
    btn.addEventListener('keydown', e => {
      const open = btn.getAttribute('aria-expanded') === 'true';
      const opts = [...list.querySelectorAll('[role="option"]')];
      let idx = opts.findIndex(x => x.classList.contains('is-active'));
      if (e.key === 'Escape') { if (open) { e.preventDefault(); closeCombobox(box, true); } return; }
      if (e.key === 'Enter' || e.key === ' ' || e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        if (!open) { openCombobox(box); return; }
        if (e.key === 'Enter' || e.key === ' ') { pickCombobox(box, opts[idx] || opts[0]); return; }
        idx = e.key === 'ArrowDown' ? Math.min(opts.length - 1, idx + 1) : Math.max(0, idx - 1);
        opts.forEach(x => x.classList.remove('is-active'));
        if (opts[idx]) opts[idx].classList.add('is-active');
        return;
      }
    });
    list.addEventListener('click', e => {
      const opt = e.target.closest('[role="option"]');
      if (opt) pickCombobox(box, opt);
    });
    list.addEventListener('pointerover', e => {
      const opt = e.target.closest('[role="option"]'); if (!opt) return;
      list.querySelectorAll('.is-active').forEach(x => x.classList.remove('is-active'));
      opt.classList.add('is-active');
    });
  });
  document.addEventListener('pointerdown', e => {
    if (!e.target.closest('.sg-combobox')) document.querySelectorAll('.sg-combobox').forEach(x => closeCombobox(x, false));
  }, true);
}

function on(id, event, handler) {
  const el = byId(id); if (el) el.addEventListener(event, handler);
}

function setDockCollapsed(collapsed) {
  state.dockCollapsed = !!collapsed;
  const dock = byId('plDock');
  const btn = byId('plBtnDockToggle');
  if (dock) dock.classList.toggle('is-collapsed', state.dockCollapsed);
  if (btn) {
    btn.setAttribute('aria-expanded', state.dockCollapsed ? 'false' : 'true');
    setIcoLabel(btn, state.dockCollapsed ? '展开控制台' : '收起控制台');
  }
}

// =====================================================================================
// 应用内快捷键：单一事实源（表）→ 分发 → 按钮提示，三者不再各写一份
// 依据：Apple HIG「标准键盘快捷键」不重定义（Command-F / Command-L / Tab / Esc 等保留）、
//       YouTube K/Space、VLC S(停止) / P(上一首) / M(静音) / L(循环)、MPV/VLC [ ](速度)、
//       Web 惯例 / 聚焦搜索、WAI-ARIA 1.1 `aria-keyshortcuts` 可发现性标注。
// 历史裁决：本仓以 D/A 替换 N/B 作下一首/上一首，不复活 N/B；L 已归详情页，
//       循环改用 R（repeat 语义）。全部为无修饰单键；输入框焦点与 ctrl/meta/alt/shift
//       组合一律不放行，避免与系统/浏览器保留快捷键冲突。
// 范围：只给播放器主视图的高频动作键补齐；设置/二维码/说明弹窗内按钮、导入导出、
//       删除/清空等破坏性动作、调试类按钮刻意不配键（Apple HIG 与安全惯例）。
// =====================================================================================
const PLAYER_SHORTCUTS = Object.freeze([
  { code: 'Space',       key: 'Space', action: 'toggle-play',    btn: 'plBtnPlay',           desc: '播放 / 暂停' },
  { code: 'KeyK',        key: 'K',     action: 'toggle-play',    btn: 'plBtnPlay',           desc: '播放 / 暂停（YouTube K）' },
  { code: 'KeyS',        key: 'S',     action: 'stop',           btn: 'plBtnStop',           desc: '停止（VLC S）' },
  { code: 'KeyD',        key: 'D',     action: 'next',           btn: 'plBtnNext',           desc: '下一首' },
  { code: 'KeyA',        key: 'A',     action: 'previous',       btn: 'plBtnPrev',           desc: '上一首' },
  { code: 'KeyP',        key: 'P',     action: 'previous',       btn: 'plBtnPrev',           desc: '上一首（VLC P）' },
  { code: 'KeyM',        key: 'M',     action: 'mute',           btn: 'plBtnMute',           desc: '静音（VLC M）' },
  { code: 'KeyL',        key: 'L',     action: 'detail',         btn: 'plBtnOpenDetail',     desc: '打开详情页' },
  { code: 'KeyI',        key: 'I',     action: 'detail',         btn: 'plBtnOpenDetail',     desc: '打开详情页（Info）' },
  { code: 'KeyF',        key: 'F',     action: 'favorite',       btn: 'plBtnFavToggle',      desc: '收藏当前（favorite）' },
  { code: 'KeyR',        key: 'R',     action: 'repeat-cycle',   btn: '',                    desc: '循环模式轮转（repeat）' },
  { code: 'KeyH',        key: 'H',     action: 'shuffle',        btn: 'plBtnShuffle',        desc: '随机开关（sHuffle）' },
  { code: 'KeyG',        key: 'G',     action: 'desktop-lyric',  btn: 'plBtnDesktopLyric',   desc: '桌面歌词' },
  { code: 'KeyW',        key: 'W',     action: 'mini-window',    btn: 'plBtnAppleMini',      desc: '迷你窗口（Window）' },
  { code: 'KeyV',        key: 'V',     action: 'spectrum',       btn: 'plBtnSpectrum',       desc: '音乐可视化（Visualization）' },
  { code: 'KeyC',        key: 'C',     action: 'dock',           btn: 'plBtnDockToggle',     desc: '折叠 / 展开控制台' },
  { code: 'KeyO',        key: 'O',     action: 'local-dir',      btn: 'plBtnLocalDir',       desc: '选择本地目录（Open）' },
  { code: 'Slash',       key: '/',     action: 'search-focus',   btn: 'plQuery',             desc: '聚焦搜索框' },
  { code: 'ArrowLeft',   key: '←',     action: 'seek-back',      btn: '',                    desc: '后退 5 秒' },
  { code: 'ArrowRight',  key: '→',     action: 'seek-forward',   btn: '',                    desc: '前进 5 秒' },
  { code: 'ArrowUp',     key: '↑',     action: 'volume-up',      btn: '',                    desc: '音量 +5%' },
  { code: 'ArrowDown',   key: '↓',     action: 'volume-down',    btn: '',                    desc: '音量 −5%' },
  { code: 'BracketLeft', key: '[',     action: 'rate-down',      btn: '',                    desc: '倍速降一档' },
  { code: 'BracketRight',key: ']',     action: 'rate-up',        btn: '',                    desc: '倍速升一档' },
  { code: 'Digit1',      key: '1',     action: 'lib-tab-results',   btn: 'plNavResults',   desc: '切到搜索结果' },
  { code: 'Digit2',      key: '2',     action: 'lib-tab-queue',     btn: 'plNavQueue',     desc: '切到播放队列' },
  { code: 'Digit3',      key: '3',     action: 'lib-tab-favorites', btn: 'plNavFavorites', desc: '切到我的收藏' },
  { code: 'Digit4',      key: '4',     action: 'lib-tab-playlists', btn: 'plNavPlaylists', desc: '切到我的歌单' },
  { code: 'Digit5',      key: '5',     action: 'lib-tab-recent',    btn: 'plNavRecent',    desc: '切到最近播放' },
  { code: 'Digit6',      key: '6',     action: 'lib-tab-local',     btn: 'plNavLocal',     desc: '切到本地音乐' }
]);

const RATE_STEPS = Object.freeze([0.5, 0.75, 1, 1.25, 1.5, 2]);

/** 表 → 动作。返回是否已处理（决定要不要 preventDefault）。 */
function dispatchShortcut(action) {
  const step = (arr, cur, dir) => arr[(arr.indexOf(cur) + dir + arr.length) % arr.length];
  switch (action) {
    case 'toggle-play': handleTogglePlay(); return true;
    case 'stop': handleStop(); return true;
    case 'next': loadNextFromBackend(true); return true;
    case 'previous': handlePrevious(); return true;
    case 'mute': toggleMute(); return true;
    case 'detail': if (!state.detailOpen) openDetailPage(byId('plBtnOpenDetail')); return true;
    case 'favorite': toggleFavoriteCurrent(); return true;
    case 'repeat-cycle': chooseRepeat(step(['none', 'track', 'playlist'], state.repeatMode, 1)); return true;
    case 'shuffle': toggleShuffle(); return true;
    case 'desktop-lyric': toggleDesktopLyric(); return true;
    case 'mini-window': toggleAppleMini(); return true;
    case 'spectrum': toggleSpectrum(); return true;
    case 'dock': setDockCollapsed(!state.dockCollapsed); return true;
    case 'local-dir': chooseLocalDir(); return true;
    case 'search-focus': { const q = byId('plQuery'); if (q) { q.focus(); q.select(); } return true; }
    case 'seek-back': case 'seek-forward': {
      if (!audio || !Number.isFinite(audio.duration)) return true;
      const delta = action === 'seek-forward' ? 5 : -5;
      audio.currentTime = Math.max(0, Math.min(audio.duration, (audio.currentTime || 0) + delta));
      syncPositionToBackend(); updateMediaSessionPosition(); return true;
    }
    case 'volume-up': case 'volume-down': {
      state.volume = Math.max(0, Math.min(1, state.volume + (action === 'volume-up' ? 0.05 : -0.05)));
      state.muted = false;
      onVolumeInput(); return true;
    }
    case 'rate-down': case 'rate-up': {
      const base = RATE_STEPS.includes(state.rate) ? state.rate
        : RATE_STEPS.reduce((a, b) => Math.abs(b - state.rate) < Math.abs(a - state.rate) ? b : a);
      chooseRate(step(RATE_STEPS, base, action === 'rate-up' ? 1 : -1)); return true;
    }
    default:
      if (action.startsWith('lib-tab-')) { switchTab(action.slice(8)); return true; }
      return false;
  }
}

/** 可发现性：给按钮挂 aria-keyshortcuts 与 tooltip 键帽数据，不改 aria-label / data-tip 主体文字。 */
function applyShortcutHints() {
  const byBtn = new Map();
  for (const s of PLAYER_SHORTCUTS) {
    if (!s.btn) continue;
    if (!byBtn.has(s.btn)) byBtn.set(s.btn, []);
    byBtn.get(s.btn).push(s.key);
  }
  for (const [id, keys] of byBtn) {
    const el = byId(id); if (!el) continue;
    el.setAttribute('aria-keyshortcuts', keys.join(' '));
    if (el.classList.contains('sg-ico-btn')) el.dataset.shortcut = keys.join(' / ');
  }
}

function installPlayerShortcuts() {
  applyShortcutHints();
  document.addEventListener('keydown', e => {
    const p = byId('playerView'); if (!p || p.hidden) return;
    if (e.key === 'Escape' || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const tag = (e.target && e.target.tagName) || '';
    if (['INPUT', 'TEXTAREA', 'SELECT'].includes(tag)) return;
    const row = PLAYER_SHORTCUTS.find(s => s.code === e.code);
    if (!row) return;
    if (dispatchShortcut(row.action)) e.preventDefault();
  });
}

function initPlayer() {
  if (!byId('playerView')) return;
  wireAudio();
  buildSourceChips();
  state.recent = Array.isArray(loadLocalJson('sg_recent', [])) ? loadLocalJson('sg_recent', []) : [];
  state.playStats = loadLocalJson('sg_play_stats', { plays: 0, ms: 0 }) || { plays: 0, ms: 0 };
  applyEqPreset(loadLocalJson('sg_eq_preset', 'flat'));
  updateRateUI(); updateVolumeUI(); updateRepeatUI(); setPlayStateVisual('idle');
  setInterval(tickSleepTimer, 1000);
  on('btnTopPlayer', 'click', showPlayer);
  on('dlMiniPlay', 'click', () => { if (!currentTrack()) { showPlayer(); return; } handleTogglePlay(); });
  on('dlMiniNext', 'click', () => loadNextFromBackend(true));
  on('dlMiniOpen', 'click', showPlayer);
  initComboboxes();
  document.addEventListener('sg-combobox-change', e => {
    const d = e && e.detail || {};
    if (d.id === 'plEqPreset') { applyEqPreset(d.value); saveLocalJson('sg_eq_preset', state.eqPreset); }
    else if (d.id === 'plSleepTimer') setSleepTimer(d.value);
  });
  on('plBtnSpectrum', 'click', () => toggleVisualizer());
  on('sgVizClose', 'click', () => toggleVisualizer(false));
  on('btnJumpPlayer', 'click', showPlayer);
  on('btnBackDownload', 'click', showDownload);
  on('plBtnSettings', 'click', () => { const d = byId('dlgSettings'); if (d) d.hidden = false; });
  on('plBtnSearch', 'click', () => { performSearch(); });
  on('plQuery', 'keydown', e => { if (e.key === 'Enter') { e.preventDefault(); performSearch(); } });
  document.querySelectorAll('#playerView [data-lib-tab]').forEach(b => b.addEventListener('click', () => { switchTab(b.dataset.libTab); }));
  on('plList', 'click', e => {
    const wrap = e.target.closest('.pl-row-wrap');
    const id = wrap && wrap.querySelector('.pl-row[data-id]') ? wrap.querySelector('.pl-row[data-id]').dataset.id : '';
    if (e.target.closest('.pl-row-play')) {
      e.preventDefault();
      if (e.detail > 1) return;
      if (state.activeTab === 'local') {
        const t = state.localTracks.find(x => x.id === id);
        if (t) playLocalTrack(t);
      } else if (id) playTrackFromList(id);
      return;
    }
    if (e.target.closest('.pl-row-add')) {
      e.preventDefault();
      const t = currentListTracks().find(x => x.id === id);
      if (t) openAddToPlaylistMenu(t, e.target.closest('.pl-row-add'));
      return;
    }
    if (e.target.closest('.pl-row-dl')) { e.preventDefault(); if (id) downloadTrackById(id); return; }
    if (e.target.closest('.pl-row-fav')) { e.preventDefault(); if (id) toggleFavoriteById(id); return; }
    const plRow = e.target.closest('.pl-row[data-playlist]');
    if (plRow) {
      state.activePlaylistId = plRow.dataset.playlist;
      const pl = activePlaylist(); const input = byId('plPlaylistName'); if (input && pl) input.value = pl.name || '';
      renderAll(); setStatus('已打开歌单「' + (pl ? pl.name : '') + '」，点曲目右侧三角形即可播放。'); return;
    }
    // 主行只展示曲目信息，不再有「单击选中」状态。
  });
  on('plList', 'dblclick', e => {
    if (e.target.closest('.pl-row-play')) return;
    const row = e.target.closest('.pl-row[data-id]'); if (!row) return;
    if (state.activeTab === 'local') {
      const t = state.localTracks.find(x => x.id === row.dataset.id);
      if (t) playLocalTrack(t);
    } else playTrackFromList(row.dataset.id);
  });
  on('plList', 'dragstart', e => {
    if (!isDragSortTab()) return;
    const wrap = e.target.closest('.pl-row-wrap[data-drag-idx]'); if (!wrap) return;
    state.dragIdx = Number(wrap.dataset.dragIdx);
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/plain', String(state.dragIdx));
  });
  on('plList', 'dragover', e => {
    if (state.dragIdx == null) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
  });
  on('plList', 'drop', async e => {
    if (state.dragIdx == null) return;
    e.preventDefault();
    const from = state.dragIdx;
    const wrap = e.target.closest('.pl-row-wrap[data-drag-idx]');
    const to = wrap ? Number(wrap.dataset.dragIdx) : -1;
    state.dragIdx = null;
    if (state.activeTab === 'queue') { await reorderQueueDrop(from, to); return; }
    const pl = activePlaylist();
    if (!pl || !pl.tracks || to < 0 || to >= pl.tracks.length || from === to) return;
    const before = pl.tracks.map(t => t.id);
    const next = before.slice();
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved);
    const r = await rawInvoke('playlist_reorder', { id: pl.id, order: next });
    if (!r.ok || !(r.value && r.value.ok)) {
      setStatus('调整歌单顺序失败：' + ((r.value && r.value.message) || r.error || '未知原因'));
      return;
    }
    pl.tracks.sort((a, b) => next.indexOf(a.id) - next.indexOf(b.id));
    pl.updatedAt = new Date().toISOString();
    renderAll();
    setStatus('已更新歌单「' + (pl.name || '') + '」的曲目顺序');
  });
  on('plList', 'dragend', () => { state.dragIdx = null; });
  on('plBtnClearQueue', 'click', clearQueue);
  on('plBtnFavToggle', 'click', toggleFavoriteCurrent);
  // 详情页
  on('plBtnOpenDetail', 'click', e => openDetailPage(e.currentTarget));
  on('plBtnCloseDetail', 'click', closeDetailPage);
  on('plBtnDetailDockToggle', 'click', () => setDetailDockOpen(!state.detailDockOpen));
  on('plCoverBox', 'dblclick', () => openDetailPage(byId('plBtnOpenDetail')));
  document.addEventListener('keydown', e => {
    if (e.key === 'Escape') {
      if (state.collectionDialog) { e.preventDefault(); closeCollectionDialog(); return; }
      closePickMenu();
      if (state.detailOpen) { e.preventDefault(); closeDetailPage(); return; }
      return;
    }
    if (state.detailOpen) trapDetailFocus(e);
  });
  installLongPress();
  on('plBtnPlaySelected', 'click', playAllInCurrentList);
  on('plBtnAddToPlaylistCurrent', 'click', e => { openAddToPlaylistMenu(currentTrack(), e.currentTarget); });
  on('plBtnDockToggle', 'click', () => setDockCollapsed(!state.dockCollapsed));
  on('plBtnCreatePlaylist', 'click', e => openCollectionDialog('playlist-create', { trigger: e.currentTarget }));
  on('plBtnCreateFolder', 'click', e => openCollectionDialog('folder-create', { trigger: e.currentTarget }));
  on('plBtnCoverFromTrack', 'click', async () => {
    const t = currentTrack();
    if (!t || !t.cover) { setStatus('当前曲目没有封面，可自己上传一张'); return; }
    await applyPlaylistCover(t.cover);
  });
  on('plBtnFolderCoverFromTrack', 'click', async () => {
    const t = currentTrack();
    if (!t || !t.cover) { setStatus('当前曲目没有封面，可自己上传一张'); return; }
    await applyFolderCover(t.cover);
  });
  on('plBtnUploadCover', 'click', () => { const f = byId('plPlaylistCoverFile'); if (f) f.click(); });
  on('plPlaylistCoverFile', 'change', e => {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    compressImageFile(file, async data => {
      if (data) await applyPlaylistCover(data);
      else setStatus('图片读取失败，未采用');
      e.target.value = '';
    });
  });
  on('plBtnUploadFolderCover', 'click', () => { const f = byId('plFolderCoverFile'); if (f) f.click(); });
  on('plFolderCoverFile', 'change', e => {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    compressImageFile(file, async data => {
      if (data) await applyFolderCover(data);
      else setStatus('图片读取失败，未采用');
      e.target.value = '';
    });
  });
  on('plBtnClearPlaylistCover', 'click', () => applyPlaylistCover(''));
  on('plBtnClearFolderCover', 'click', () => applyFolderCover(''));
  on('plBtnSaveCollection', 'click', saveCollectionDialog);
  on('plBtnCancelCollection', 'click', closeCollectionDialog);
  on('plBtnCloseCollection', 'click', closeCollectionDialog);
  on('plPlaylistForm', 'submit', e => { e.preventDefault(); void saveCollectionDialog(); });
  on('plFolderForm', 'submit', e => { e.preventDefault(); void saveCollectionDialog(); });
  on('plCollectionDlg', 'pointerdown', e => { if (e.target === e.currentTarget) closeCollectionDialog(); });
  on('plCollectionDlg', 'keydown', handleCollectionDialogKey);
  on('plMyPlaylists', 'contextmenu', e => {
    const card = e.target.closest('[data-playlist]');
    if (!card) return;
    e.preventDefault(); e.stopPropagation();
    openPlaylistContextMenu(card.dataset.playlist, e.clientX, e.clientY, card);
  });
  on('plFolderGrid', 'contextmenu', e => {
    const card = e.target.closest('[data-folder]');
    if (!card) return;
    e.preventDefault(); e.stopPropagation();
    openFolderContextMenu(card.dataset.folder, e.clientX, e.clientY, card);
  });
  ['plBtnCreatePlaylist', 'plNavPlaylists'].forEach(id => on(id, 'contextmenu', e => {
    e.preventDefault(); e.stopPropagation();
    openCollectionNavMenu('playlists', e.clientX, e.clientY, e.currentTarget);
  }));
  ['plBtnCreateFolder', 'plNavFavorites'].forEach(id => on(id, 'contextmenu', e => {
    e.preventDefault(); e.stopPropagation();
    openCollectionNavMenu('favorites', e.clientX, e.clientY, e.currentTarget);
  }));
  ['plAddToPlaylistMenu', 'plFavFolderMenu'].forEach(id => {
    on(id, 'click', e => {
      const item = e.target.closest('.sg-pick-item, .sg-pick-create');
      if (!item || item.disabled) return;
      e.preventDefault(); e.stopPropagation();
      applyPick(item);
    });
  });
  on('plFolderGrid', 'click', async e => {
    const card = e.target.closest('[data-folder]');
    if (!card) return;
    state.activeFolderId = card.dataset.folder;
    renderFolderGrid();
    const f = state.folders.find(x => x.id === state.activeFolderId);
    setStatus('已选中收藏夹「' + (f ? f.name : '') + '」；右键可重命名、换封面或删除，曲目归属在长按弹窗里调整');
  });
  on('plMyPlaylists', 'click', async e => {
    const card = e.target.closest('[data-playlist]');
    if (!card) return;
    await openPlaylistById(card.dataset.playlist);
  });
  document.addEventListener('pointerdown', e => {
    const m = state.pickMenu;
    if (!m) return;
    const id = m.which === 'playlist' ? 'plAddToPlaylistMenu' : 'plFavFolderMenu';
    const menu = byId(id);
    if (menu && !menu.contains(e.target) && !e.target.closest('.pl-row-add, #plBtnAddToPlaylistCurrent, .pl-row-fav, #plBtnFavToggle')) closePickMenu();
  });
  document.addEventListener('keydown', e => {
    if (e.key === 'Escape') {
      if (state.visualizer) { toggleVisualizer(false); return; }
      closePickMenu();
    }
  });

  on('plBtnResolve', 'click', resolveCurrentExplicit);
  on('plBtnMediaSession', 'click', syncExplicitMediaControls);
  on('plBtnMpris', 'click', showMprisData);
  on('plBtnRefreshLibrary', 'click', () => refreshLibrary(true));
  on('plBtnLibraryReady', 'click', inspectLibraryReady);
  on('plBtnRenamePlaylist', 'click', saveCollectionDialog);
  on('plBtnDeletePlaylist', 'click', () => deletePlaylist(state.activePlaylistId));
  on('plBtnRefreshPlaylists', 'click', async () => {
    if (!await refreshPlaylists()) return;
    if (!await refreshStats()) return;
    setStatus('歌单已刷新，共 ' + state.playlists.length + ' 个');
  });
  on('plBtnAddToPlaylist', 'click', addCurrentToPlaylist);
  on('plBtnRemoveFromPlaylist', 'click', removeCurrentFromPlaylist);
  on('plBtnPlayPlaylist', 'click', playActivePlaylist);
  on('plBtnExportXspf', 'click', () => exportPlaylist('xspf'));
  on('plBtnExportM3u8', 'click', () => exportPlaylist('m3u8'));
  on('plBtnCopyExport', 'click', copyExport);
  on('plBtnImportXspf', 'click', () => importPlaylist('xspf'));
  on('plBtnImportM3u8', 'click', () => importPlaylist('m3u8'));
  on('plBtnPrev', 'click', handlePrevious);
  on('plBtnPlay', 'click', handleTogglePlay);
  on('plBtnStop', 'click', handleStop);
  on('plBtnNext', 'click', () => loadNextFromBackend(true));
  on('plBtnSyncState', 'click', async () => {
    await refreshBackendPosition();
    const st = await rawInvoke('player_state');
    if (!st.ok || !st.value) { setStatus('读取后端状态失败：' + (st.error || '无返回')); return; }
    const s = st.value;
    setStatus('后端播放状态：' + (s.playbackStatus || '未知') + ' · 队列 ' + (s.queueLength || 0) + ' 首 · 倍速 ' + (s.rate || 1) + '× · 音量 ' + Math.round((Number(s.volume) || 0) * 100) + '% · 位置 ' + fmtTime((s.positionUs || 0) / 1e6));
  });
  on('plSeek', 'input', () => { state.seeking = true; const seek = byId('plSeek'); const dur = durationForUi(); const el = byId('plElapsed'); if (el && dur > 0) el.textContent = fmtTime(Number(seek.value) / 1000 * dur); });
  on('plSeek', 'change', handleSeekCommit);
  on('plVolume', 'input', onVolumeInput);
  on('plBtnMute', 'click', toggleMute);
  // 控制台（#plDock）会被整体搬进详情页，一次性 querySelectorAll 的绑定虽随节点保留，
  // 但重渲染/节点重建后就会失效；改为 document 级委托，与节点位置无关。
  document.addEventListener('click', e => {
    const rate = e.target && e.target.closest ? e.target.closest('.pl-rate') : null;
    if (rate) { chooseRate(rate.dataset.rate); return; }
    const rep = e.target && e.target.closest ? e.target.closest('.pl-repeat') : null;
    if (rep) chooseRepeat(rep.dataset.repeat);
  });
  const shuffleBtn = byId('plBtnShuffle');
  if (shuffleBtn) shuffleBtn.title = '后端按固定规则轮转队列顺序，不是等概率的随机洗牌';
  on('plBtnShuffle', 'click', toggleShuffle);
  installPlayerShortcuts();
  initDesktopFeatures();
  renderNowPlaying(); renderAll();
  ensureStreamProxy().then(() => renderAll());
}


// =====================================================================================
// 桌面形态层：Apple 式迷你窗口 / 桌面歌词 / gapless 双缓冲 / 本地音乐 / OS 全局快捷键
// -------------------------------------------------------------------------------------
// 依据：Apple 音乐迷你播放器（极小窗口 + 悬停浮现控制项 + 可置顶）、网易云迷你模式（横条 +
// 拖拽贴边）、Sylvakru ViewMode（normal/mini/bigPicture，进入时缩窗 + 恢复上次位置）、
// Tauri v2 Window Management / Window Customization / Asset Protocol Scope /
// tauri-plugin-global-shortcut 的 on_shortcut + Emitter 事件系统。
// 口径：迷你模式是原生窗口缩放（setSize / setAlwaysOnTop / setDecorations），
// 不是页面内隐藏元素；页面内精简布局已整体移除，不保留任何入口与状态。
// =====================================================================================

const DESKTOP_MINI_SIZE = Object.freeze({ width: 360, height: 200 });
const GLOBAL_ACTIONS = Object.freeze([
  'toggle-play', 'previous', 'next', 'desktop-lyric', 'mini-window',
  'stop', 'volume-up', 'volume-down', 'favorite'
]);

/** gapless 双缓冲：用已预热的 <audio> 接替主输出节点，跳过重新 load 的缓冲间隙。 */
function activateGaplessBuffer(nextId) {
  const buf = state.prefetchAudioEl;
  const old = audio;
  if (!buf || !old || !old.parentNode || state.prefetchFor !== nextId) return false;
  if (!buf.getAttribute('src')) return false;
  try { old.pause(); } catch (e) { /* 节点即将被替换 */ }
  old.removeAttribute('src');
  old.id = 'plSpareAudio';
  buf.id = 'plAudio';
  buf.preload = 'auto';
  old.replaceWith(buf);
  wireAudio(buf); // 事件绑定随节点迁移，旧节点连同监听器一起释放
  state.prefetchAudioEl = null; // 不复用带旧监听的裸节点，下一轮建干净的预热元素
  state.prefetchFor = '';
  state.prefetchUrl = '';
  state.gaplessReadyFor = nextId;
  return true;
}

// ---------------------------------------------------------------- Apple 式迷你窗口

function renderAppleMini() {
  const box = byId('sgMiniOverlay');
  if (box) box.hidden = !state.appleMini;
  document.body.classList.toggle('sg-apple-mini', state.appleMini);
  const btn = byId('plBtnAppleMini');
  if (btn) btn.setAttribute('aria-pressed', state.appleMini ? 'true' : 'false');
  const t = currentTrack();
  const img = byId('sgMiniCover');
  if (img) img.src = t && t.cover ? playableCoverUrl(t.cover) : '';
  const title = byId('sgMiniTitle');
  const artist = byId('sgMiniArtist');
  if (title) title.textContent = t ? (t.title || '未命名') : '未在播放';
  if (artist) artist.textContent = t ? (t.artist || '未知歌手') : '';
  const pb = byId('sgMiniPlay');
  if (pb) {
    const use = pb.querySelector('use');
    if (use) use.setAttribute('href', state.phase === 'playing' ? '#ico-pause' : '#ico-play');
    setIcoLabel(pb, state.phase === 'playing' ? '暂停' : '播放');
  }
}

async function toggleAppleMini(force) {
  const want = typeof force === 'boolean' ? force : !state.appleMini;
  if (want === state.appleMini) return;
  const r = await rawInvoke(want ? 'mini_window_enter' : 'mini_window_exit', {});
  if (!r.ok) {
    const msg = '迷你窗口切换失败：' + r.error;
    setStatus(msg);
    setOutput(msg, 'error');
    if (typeof window.setStatus === 'function') window.setStatus(msg); // 小球气泡，视图内可见
    renderAppleMini(); // 状态不变，按钮 aria-pressed 与浮层保持一致
    return;
  }
  state.appleMini = want;
  renderAppleMini();
  setStatus(want ? '已进入迷你窗口（封面可拖动，悬停显示控制项）' : '已退出迷你窗口');
}

// ---------------------------------------------------------------- 桌面歌词

function isDesktopLyricWindow() {
  // 首信任 Rust initialization_script 注入的窗口标记；URL hash 只作兜底。
  // 只靠 hash 时，前端协议对 fragment 的处理差异会让歌词浮窗误装成主界面。
  return window.__SG_DESKTOP_LYRIC__ === true || window.location.hash === '#desktop-lyric';
}

function renderDesktopLyricPayload(p) {
  const box = byId('sgLyricLines');
  if (!box) return;
  const data = p || {};
  const lines = String(data.text || (data.title ? '正在播放：' + data.title : '暂无歌词'))
    .replace(/\r\n?/g, '\n').split('\n').filter(s => s.trim()).slice(0, 40);
  box.replaceChildren();
  lines.forEach((s, i) => {
    const d = document.createElement('div');
    d.className = 'sg-lyric-line' + (i === Number(data.index) ? ' on' : '');
    d.textContent = s.trim();
    box.appendChild(d);
  });
}

function lyricDiag(msg) {
  const d = byId('sgLyricDiag');
  if (!d) return;
  d.textContent = msg; d.hidden = false;
  if (typeof console !== 'undefined' && console.warn) console.warn('[桌面歌词] ' + msg);
}

function initDesktopLyricWindow() {
  // class 已由 index.html <head> 的内联 critical 首帧加上；这里补齐 body 与形态。
  document.documentElement.classList.add('is-lyric-window');
  document.body.classList.add('is-lyric-window');
  const root = byId('sgDesktopLyric'); if (root) root.hidden = false;
  const ev = window.__TAURI__ && window.__TAURI__.event;
  // 窗口自诊断：把「白框无歌词」变成能定位的信息，而不是靠猜。
  const mark = window.__SG_DESKTOP_LYRIC__ === true ? '标记✓' : (window.location.hash === '#desktop-lyric' ? 'hash✓' : '标记✗');
  const ipc = ev && ev.listen ? 'IPC✓' : 'IPC✗';
  const diagBase = '桌面歌词 ' + mark + ' ' + ipc;
  if (!ev || !ev.listen) lyricDiag(diagBase + '：Tauri 事件通道不可用，无法接收歌词');
  if (ev && ev.listen) {
    ev.listen('sg-lyric-push', e => renderDesktopLyricPayload(e && e.payload));
    // 握手：窗口刚创建时主窗口的首次推送可能早于监听注册，主动请求一次重放。
    if (ev.emit) ev.emit('sg-lyric-request', {});
    else lyricDiag(diagBase + '：无 emit 能力，首次歌词可能延迟');
  }
  // 拖拽改 document 级委托：逐节点绑定在形态未初始化/重渲染后丢失，且旧实现静默吞错。
  document.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    const hit = e.target.closest && e.target.closest('#sgDesktopLyric');
    if (!hit || e.target.closest('button')) return;
    rawInvoke('desktop_lyric_drag', {}).then(r => {
      if (!r || !r.ok) lyricDiag(diagBase + '：拖拽失败 ' + ((r && r.error) || '未知错误'));
    }).catch(err => lyricDiag(diagBase + '：拖拽异常 ' + err));
  });
  const close = byId('sgLyricClose');
  // 关闭只调 Rust 命令；由 desktop_lyric_toggle 的 emit_to("main") 统一回写主窗口 state。
  if (close) close.addEventListener('click', () => rawInvoke('desktop_lyric_toggle', { enabled: false }));
  renderDesktopLyricPayload({ text: '等待主窗口播放…' });
}

/** 由 Rust emit_to("main") 或本机命令返回共同调用，保证 state / aria / 推送三点一致。 */
function applyDesktopLyricState(open) {
  state.desktopLyric = Boolean(open);
  const btn = byId('plBtnDesktopLyric');
  if (btn) btn.setAttribute('aria-pressed', state.desktopLyric ? 'true' : 'false');
  if (state.desktopLyric) pushDesktopLyrics();
}

function pushDesktopLyrics() {
  if (!state.desktopLyric || isDesktopLyricWindow()) return;
  const t = currentTrack();
  // 必须按「行」推送：plLyrics.textContent 把所有 span 连成一串无换行文本，
  // 歌词窗口按 \n 分行后永远只有 1 行，行号 index 也永远对不上（白色方框内无歌词的根因之一）。
  const lines = Array.isArray(state.lyricLines) ? state.lyricLines.map(x => x && x.text).filter(Boolean) : [];
  const fallback = byId('plLyrics');
  const text = lines.length ? lines.join('\n') : (fallback ? String(fallback.textContent || '').trim() : '');
  rawInvoke('desktop_lyric_sync', {
    text,
    index: lines.length ? Number(state.lyricIdx) : -1,
    title: t ? (t.title || '') : '',
    artist: t ? (t.artist || '') : ''
  });
}

async function toggleDesktopLyric(force) {
  const want = typeof force === 'boolean' ? force : !state.desktopLyric;
  if (isDesktopLyricWindow()) return;
  const r = await rawInvoke('desktop_lyric_toggle', { enabled: want });
  if (!r.ok || (r.value && r.value.ok === false)) {
    setStatus('桌面歌词切换失败：' + ((r.value && r.value.message) || r.error));
    return;
  }
  applyDesktopLyricState(want);
  setStatus(want ? '桌面歌词浮窗已开启' : '桌面歌词浮窗已关闭');
}

// ---------------------------------------------------------------- 本地音乐

async function chooseLocalDir() {
  const dlg = window.__TAURI__ && window.__TAURI__.dialog;
  if (!dlg || !dlg.open) { setStatus('文件对话框不可用，无法选择本地目录'); return; }
  const picked = await dlg.open({ directory: true, multiple: false });
  if (!picked || typeof picked !== 'string') { setStatus('未选择目录'); return; }
  const allow = await rawInvoke('local_allow_dir', { dir: picked });
  if (!allow.ok || (allow.value && allow.value.ok === false)) {
    setStatus('目录未获 asset 作用域放行：' + ((allow.value && allow.value.message) || allow.error)); return;
  }
  const r = await rawInvoke('local_scan', { dir: picked });
  if (!r.ok) { setStatus('本地扫描失败：' + r.error); return; }
  state.localDir = picked;
  state.localTracks = Array.isArray(r.value) ? r.value : [];
  saveLocalJson('sg_local_dir', picked);
  renderAll();
  setStatus('已扫描 ' + state.localTracks.length + ' 首本地音频');
}

function playLocalTrack(t) {
  if (!t || !t.path || !audio) return;
  const core = window.__TAURI__ && window.__TAURI__.core;
  if (!core || !core.convertFileSrc) { setStatus('asset 协议桥不可用'); return; }
  const src = core.convertFileSrc(t.path);
  audio.pause();
  audio.removeAttribute('crossorigin');
  audio.src = src;
  audio.volume = state.volume;
  audio.muted = state.muted;
  audio.playbackRate = state.rate;
  audio.play().then(() => {
    setAudioPhase('playing');
    setStatus('正在播放本地文件：' + (t.title || t.fileName));
  }).catch(e => setStatus('本地文件播放失败：' + (e && e.message ? e.message : String(e))));
}

async function openLocalTagEditor(id) {
  const t = state.localTracks.find(x => x.id === id);
  const dlg = byId('sgLocalTagDlg');
  if (!t || !dlg) return;
  byId('sgTagPath').value = t.path;
  byId('sgTagTitle').value = t.title || '';
  byId('sgTagArtist').value = t.artist || '';
  byId('sgTagAlbum').value = t.album || '';
  dlg.hidden = false;
  dlg.dataset.path = t.path;
}

async function saveLocalTagEdit() {
  const dlg = byId('sgLocalTagDlg');
  if (!dlg) return;
  const path = dlg.dataset.path || '';
  const r = await rawInvoke('local_write_tags', {
    path,
    title: byId('sgTagTitle').value || '',
    artist: byId('sgTagArtist').value || '',
    album: byId('sgTagAlbum').value || ''
  });
  if (!r.ok || (r.value && r.value.ok === false)) {
    setStatus('标签写入失败：' + ((r.value && r.value.message) || r.error)); return;
  }
  dlg.hidden = true;
  const scan = await rawInvoke('local_scan', { dir: state.localDir });
  if (scan.ok && Array.isArray(scan.value)) { state.localTracks = scan.value; renderAll(); }
  setStatus('标签已写回并回读校验');
}

// ---------------------------------------------------------------- 队列拖拽排序

async function reorderQueueDrop(from, to) {
  const tracks = state.queue;
  if (to < 0 || to >= tracks.length || from === to) return;
  const before = tracks.map(t => t.id);
  const order = before.slice();
  const [moved] = order.splice(from, 1);
  order.splice(to, 0, moved);
  const r = await rawInvoke('queue_reorder', { order });
  if (!r.ok || (r.value && r.value.ok === false)) {
    setStatus('队列重排失败：' + ((r.value && r.value.message) || r.error)); return;
  }
  const cur = currentTrack();
  state.queue.sort((a, b) => order.indexOf(a.id) - order.indexOf(b.id));
  if (cur) state.currentIndex = state.queue.findIndex(t => t.id === cur.id);
  renderAll();
  setStatus('播放队列顺序已更新且当前曲目保持不变');
}

// ---------------------------------------------------------------- OS 全局快捷键

function handleGlobalShortcut(action) {
  switch (action) {
    case 'toggle-play': handleTogglePlay(); break;
    case 'previous': handlePrevious(); break;
    case 'next': loadNextFromBackend(true); break;
    case 'desktop-lyric': toggleDesktopLyric(); break;
    case 'mini-window': toggleAppleMini(); break;
    case 'stop': handleStop(); break;
    case 'volume-up': case 'volume-down': {
      state.volume = Math.max(0, Math.min(1, state.volume + (action === 'volume-up' ? 0.05 : -0.05)));
      state.muted = false;
      onVolumeInput(); break;
    }
    case 'favorite': toggleFavoriteCurrent(); break;
    default: break;
  }
}

function initDesktopFeatures() {
  if (isDesktopLyricWindow()) { initDesktopLyricWindow(); return; }
  // 迷你窗口与桌面歌词按钮（图形按钮 + 可访问名 + body 层 tooltip）
  on('plBtnAppleMini', 'click', () => toggleAppleMini());
  on('plBtnDesktopLyric', 'click', () => toggleDesktopLyric());
  on('plBtnLocalDir', 'click', chooseLocalDir);
  on('sgMiniExit', 'click', () => toggleAppleMini(false));
  on('sgMiniPlay', 'click', handleTogglePlay);
  on('sgMiniPrev', 'click', handlePrevious);
  on('sgMiniNext', 'click', () => loadNextFromBackend(true));
  on('sgMiniLyric', 'click', () => toggleDesktopLyric());
  const miniBox = byId('sgMiniOverlay');
  if (miniBox) miniBox.addEventListener('mousedown', e => {
    if (e.button !== 0 || e.target.closest('button')) return;
    rawInvoke('mini_window_drag', {});
  });
  on('sgTagSave', 'click', saveLocalTagEdit);
  on('sgTagCancel', 'click', () => { const d = byId('sgLocalTagDlg'); if (d) d.hidden = true; });
  // 本地音乐页：标签编辑走条目上的图形按钮
  on('plList', 'click', async e => {
    const edit = e.target.closest('.pl-row-local-tag');
    if (!edit) return;
    const row = edit.closest('.pl-row[data-id]');
    if (row) await openLocalTagEditor(row.dataset.id);
  });
  const ev = window.__TAURI__ && window.__TAURI__.event;
  if (ev && ev.listen) {
    ev.listen('sg-global-shortcut', e => handleGlobalShortcut(e && e.payload));
    ev.listen('sg-desktop-lyric-state', e => applyDesktopLyricState(e && e.payload));
    // 歌词浮窗创建完成后主动请求重放：补偿「首次推送早于浮窗监听注册」的竞态。
    ev.listen('sg-lyric-request', () => pushDesktopLyrics());
  }
  // 启动把原生窗口态读回页面：避免"窗口已是迷你/歌词开着，按钮却显示未开"。
  rawInvoke('mini_window_state', {}).then(r => {
    if (!r.ok) {
      setStatus('迷你窗口能力不可用：' + (r.error || '命令未响应') + '（若使用旧 exe，需重新 cargo build --release）');
      return;
    }
    if (r.value && Boolean(r.value.active) !== state.appleMini) {
      state.appleMini = Boolean(r.value.active);
      renderAppleMini();
    }
  });
  rawInvoke('desktop_lyric_state', {}).then(r => {
    if (r.ok) applyDesktopLyricState(Boolean(r.value));
  });
  // 持久化目录必须重新放行 asset 作用域并重新扫描，否则重启后本地页是空壳。
  const dir = loadLocalJson('sg_local_dir', '');
  if (dir) {
    const d = String(dir);
    state.localDir = d;
    rawInvoke('local_allow_dir', { dir: d }).then(async allow => {
      if (!allow.ok || (allow.value && allow.value.ok === false)) return;
      const r = await rawInvoke('local_scan', { dir: d });
      if (r.ok && Array.isArray(r.value)) state.localTracks = r.value;
      if (state.activeTab === 'local') renderAll();
    });
  }
  renderAppleMini();
}


window.SGPlayer = Object.freeze({ playSong: playSongFromDownload });

// 启动分流：歌词窗口形态必须在 initPlayer 之前独立判定。旧实现把
// initDesktopLyricWindow() 放在 initDesktopFeatures()（initPlayer 中段），任何前序
// 抛错都会让「加 class / 显示歌词 / 装拖拽监听」三件事一起失效 → 白框、无歌词、不能拖。
const boot = () => {
  if (isDesktopLyricWindow()) { initDesktopLyricWindow(); return; }
  initPlayer();
};
if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot, { once: true });
else boot();
