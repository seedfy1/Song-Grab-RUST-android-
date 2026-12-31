// 肥鱼音乐 · 原生前端主脚本
// 对应旧 ui_ng/main.py：悬浮球物理 + 事件契约 + Tauri 命令桥。
// 阶段3：前端交互完整可点；真后端命令在阶段4接入，当前仅 songgrab_version / ping。

// ---------------------------------------------------------------- 命令桥
// 统一走 Tauri v2 的 core.invoke；失败时返回带标记的失败结果，不伪装成后端的空返回。
const INVOKE_FAILURE = '__sgInvokeFailure';
function invokeFailure(cmd, detail) {
  return { [INVOKE_FAILURE]: true, ok: false, message: '调用失败：' + cmd + (detail ? '：' + detail : '') };
}
function isInvokeFailure(v) { return !!(v && v[INVOKE_FAILURE] === true); }
async function invoke(cmd, args = {}) {
  try {
    if (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) {
      return await window.__TAURI__.core.invoke(cmd, args);
    }
    return invokeFailure(cmd, '桌面命令桥不可用');
  } catch (e) {
    console.warn('invoke ' + cmd + ' 失败', e);
    const detail = (e && e.message) ? e.message : (typeof e === 'string' ? e : String(e || ''));
    return invokeFailure(cmd, detail);
  }
}

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

// 统一读 CommandOutcome：只在 ok 为真时提示成功文案，否则显示后端 message。
function reportOutcome(r, okText) {
  if (r && r.ok === true && !isInvokeFailure(r)) { setStatus(r.message || okText); return true; }
  setStatus((r && r.message) || (okText + '失败'));
  return false;
}

async function invokeOutcome(cmd, args, okText) {
  return reportOutcome(await invoke(cmd, args), okText);
}

function escapeHtml(s) {
  return String(s == null ? '' : s).replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));
}

// 与 B站/网易云音质按钮同口径：名称[码率k]-格式大写-扩展名，只拼实际返回字段，不补造码率或格式。
function formatSidecarQualityLabel(o) {
  const label = String((o && o.label) || (o && o.value) || '').trim();
  const base = label.replace(/\s*\d+\s*k(?:bps)?\s*$/i, '').replace(/\s+/g, '');
  const fmt = String((o && o.format) || '').trim().toLowerCase();
  const kbps = Number(o && o.bitrate);
  const rate = Number.isFinite(kbps) && kbps > 0 ? Math.round(kbps) + 'k' : '';
  if (fmt) return base + rate + '-' + fmt.toUpperCase() + '-' + fmt;
  return base + rate;
}

const SG_THUMB_NOTE_SVG = '<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path fill="currentColor" d="M12 3v10.55A4 4 0 1 0 14 17V7h4V3h-6z"/></svg>';
const SG_PLAY_ICON_SVG = '<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path fill="currentColor" d="M8 5v14l11-7z"/></svg>';
let sgCoverProxyPromise = null;
let sgCoverProxy = null;

function ensureResultCoverProxy() {
  if (!sgCoverProxyPromise) {
    sgCoverProxyPromise = invoke('stream_proxy').then(r => {
      const port = r && r.ok === true && typeof r.base === 'string' ? /^http:\/\/127\.0\.0\.1:(\d+)$/.exec(r.base) : null;
      if (port && Number(port[1]) > 0 && Number(port[1]) <= 65535 && typeof r.token === 'string' && /^[0-9a-f]{6,128}$/i.test(r.token)) {
        sgCoverProxy = Object.freeze({ base: r.base, token: r.token });
      }
      if (!sgCoverProxy) sgCoverProxyPromise = null;
      return sgCoverProxy;
    }).catch(() => { sgCoverProxyPromise = null; return null; });
  }
  return sgCoverProxyPromise;
}

function resultCoverUrl(value) {
  const raw = String(value == null ? '' : value).trim();
  const url = /^https?:\/\//i.test(raw) ? raw : (/^\/\/[^\s/]+/.test(raw) ? 'https:' + raw : '');
  if (!url) return '';
  if (sgCoverProxy) return sgCoverProxy.base + '/' + sgCoverProxy.token + '?u=' + encodeURIComponent(url);
  return url;
}

function trialCandidateSong(c) {
  const item = c && c.closest('.sg-resitem');
  const candidates = lastTrial && Array.isArray(lastTrial.items) && item ? lastTrial.items[Number(item.dataset.idx)] : null;
  const list = candidates && Array.isArray(candidates.candidates) ? candidates.candidates : [];
  return list[Number(c.dataset.ci)] || null;
}

let lastTrial = null;
let lastDownload = null;
// 用户点选的候选：key = 输入行文本，value = 候选 SongDto（下载时按它指定，跳过自动搜索）
let picked = {};
// 用户明确跳过的输入行；重新确认候选时移出，重新试搜或清空结果时重置。
let skipped = new Set();
const CAND_LIMIT = 8;
const BILI_PREVIEW_URL_RE = /^https:\/\/www\.bilibili\.com\/video\/BV[0-9A-Za-z]{10,32}$/;
// 与后端 l0::source_catalog 一致：7 个音源键、显示名与 5 个扫码源。
const SOURCE_KEYS = ['bilibili', 'netease', 'qq', 'kugou', 'kuwo', 'migu', 'joox'];
const SOURCE_LABELS = {
  bilibili: 'B站', netease: '网易', qq: 'QQ', kugou: '酷狗', kuwo: '酷我', migu: '咪咕',
  joox: 'JOOX'
};
const STUB_RISK_KEYS = ['qq', 'kugou', 'kuwo', 'migu', 'joox'];
const QR_SOURCE_KEYS = ['netease', 'qq', 'qq_wx', 'kugou', 'bilibili'];
const QR_SOURCE_LABELS = {
  netease: '网易云', qq: 'QQ音乐（QQ 登录）', qq_wx: 'QQ音乐（微信登录）',
  kugou: '酷狗', bilibili: 'B站'
};
// 音源开关：B站 / 网易沿用历史 id，其余 5 源由后端 source_catalog 驱动注入 #srcExtra。
function collectSources() {
  const out = {
    bili: !!($('#swBili') || {}).checked,
    netease: !!($('#swNetease') || {}).checked,
  };
  STUB_RISK_KEYS.forEach(k => { out[k] = !!($('#sw_' + k) || {}).checked; });
  return out;
}
function sourceLabel(key) { return SOURCE_LABELS[key] || (key || ''); }

function failedListText() {
  const res = lastDownload || lastTrial;
  if (!res || !Array.isArray(res.items)) return '（暂无失败项）';
  const lines = res.items
    .filter(it => it.ok !== true && it.state !== 'success')
    .map(it => {
      const name = it.input || (it.song && it.song.name) || '（未命名）';
      const why = it.error || it.note || it.state || '';
      return why ? name + '：' + why : name;
    });
  return lines.length ? lines.join('\n') : '（暂无失败项）';
}

/** 填充 APG combobox 的 listbox；选项由后端目录决定，首个选项为默认选中值。 */
function fillComboboxList(btn, entries) {
  if (!btn) return;
  const list = document.getElementById(btn.id + 'List');
  if (list) list.innerHTML = entries.map(([v, label], i) =>
    '<li role="option" data-value="' + escapeHtml(v) + '" aria-selected="' + (i === 0 ? 'true' : 'false') + '">' + escapeHtml(label) + '</li>').join('');
  btn.dataset.value = entries.length ? String(entries[0][0]) : '';
  const span = btn.querySelector('.sg-combobox-value');
  if (span) span.textContent = entries.length ? String(entries[0][1]) : '选择音源';
}

// ---------------------------------------------------------------- 状态提示（对应 _set_status）
function setStatus(text) {
  const ball = $('.sg-ball');
  const span = $('.sg-ball-bubble-text', ball || document);
  if (!ball || !span) return;
  span.textContent = String(text);
  ball.classList.add('show-msg');
  clearTimeout(window._sgMsgTimer);
  window._sgMsgTimer = setTimeout(() => ball.classList.remove('show-msg'), 3500);
}
window.setStatus = setStatus;

// ---------------------------------------------------------------- 弹窗 / 折叠
function openModal(id) { const m = document.getElementById(id); if (m) m.hidden = false; }
function closeModal(id) { const m = document.getElementById(id); if (m) m.hidden = true; }

// 图形按钮 tooltip 提升到 body 层：::after 伪元素会被 .sg-card 的 overflow:hidden 裁掉，
// 造成悬停文字只显示上半截（字体显示不全）。fixed 浮层不受任何祖先裁剪影响。
// WAI-ARIA tooltip 要点：hover 与键盘 focus 都触发、焦点留在按钮上、Esc 可关闭。
function initIconTooltips() {
  if (document.getElementById('sgIcoTip')) return;
  const tip = document.createElement('div');
  tip.id = 'sgIcoTip';
  tip.className = 'sg-ico-tip';
  tip.setAttribute('role', 'tooltip');
  tip.hidden = true;
  document.body.appendChild(tip);
  let current = null;
  const hide = () => {
    if (current) { current.removeAttribute('aria-describedby'); current = null; }
    tip.hidden = true;
  };
  const show = btn => {
    const text = btn.dataset.tip || btn.getAttribute('aria-label') || '';
    if (!text) { hide(); return; }
    if (current && current !== btn) current.removeAttribute('aria-describedby');
    current = btn;
    tip.textContent = text;
    // 键帽作为独立 aria-hidden 元素追加：主体提示文字（如「一键播放」）一字不改。
    const sc = btn.dataset.shortcut;
    if (sc) {
      const key = document.createElement('span');
      key.className = 'sg-ico-tip-key';
      key.setAttribute('aria-hidden', 'true');
      key.textContent = sc;
      tip.appendChild(key);
    }
    tip.hidden = false;
    const r = btn.getBoundingClientRect();
    const w = tip.offsetWidth, h = tip.offsetHeight;
    const left = Math.max(8, Math.min(r.left + r.width / 2 - w / 2, window.innerWidth - w - 8));
    let top = r.bottom + 7;
    if (top + h > window.innerHeight - 8) top = Math.max(8, r.top - h - 7);
    tip.style.left = left + 'px';
    tip.style.top = top + 'px';
    btn.setAttribute('aria-describedby', 'sgIcoTip');
  };
  // 详情页控制台的选项按钮与自定义 combobox 也走同一 body 层浮层：
  // 之前只有 .sg-ico-btn 命中，控制台里的倍速/循环/音效/定时「鼠标放上去没有字体提示」。
  const TIP_SEL = '.sg-ico-btn, .sg-qopt[data-tip], .sg-combobox-btn[data-tip]';
  const target = e => e && e.target && e.target.closest ? e.target.closest(TIP_SEL) : null;
  document.addEventListener('pointerover', e => { const b = target(e); if (b) show(b); });
  document.addEventListener('pointerout', e => { const b = target(e); if (b && b === current) hide(); });
  document.addEventListener('focusin', e => { const b = target(e); if (b) show(b); });
  document.addEventListener('focusout', e => { const b = target(e); if (b && b === current) hide(); });
  document.addEventListener('keydown', e => { if (e.key === 'Escape') hide(); });
  window.addEventListener('scroll', hide, true);
  window.addEventListener('resize', hide);
  // title 保留在 HTML 里作无 JS 兜底；有 JS 时移除，避免原生提示与浮层双份出现。
  $$(TIP_SEL.split(', ').map(x => x + '[title]').join(', ')).forEach(b => b.removeAttribute('title'));
}

// 图形按钮的动态文字：写入 sr-only 文本 + aria-label/title/data-tip，不覆盖 <svg> 图标。
function setIconButtonLabel(el, text) {
  if (!el) return;
  const lab = el.querySelector('.sg-sr');
  if (lab) lab.textContent = text;
  el.setAttribute('aria-label', text);
  el.removeAttribute('title'); // 由 body 层 tooltip 接管，避免原生提示双份出现
  el.dataset.tip = text;
}

function bindFold(btnId, bodyId, cardId, zoneName) {
  const btn = document.getElementById(btnId);
  const body = document.getElementById(bodyId);
  const card = document.getElementById(cardId);
  if (!btn || !body) return;
  btn.addEventListener('click', () => {
    const folded = body.classList.toggle('hidden');
    body.style.display = folded ? 'none' : '';
    setIconButtonLabel(btn, (folded ? '展开' : '收起') + (zoneName || ''));
    btn.classList.toggle('is-folded', folded);
    if (card) card.classList.toggle('folded', folded);
  });
}

// ---------------------------------------------------------------- 设置弹窗各页
function bindSettings() {
  const gear = $('#btnGear');
  if (gear) gear.addEventListener('click', () => openModal('dlgSettings'));
  const close = $('#btnCloseSettings');
  if (close) close.addEventListener('click', () => closeModal('dlgSettings'));

  $$('.sg-tab').forEach(tab => {
    tab.addEventListener('click', () => {
      const name = tab.dataset.pane;
      $$('.sg-tab').forEach(t => t.classList.toggle('on', t === tab));
      $$('.sg-pane').forEach(p => p.classList.toggle('on', p.dataset.pane === name));
    });
  });

  // 常规页折叠框：B站音质 / 网易云音质，展开态用 .open 控制。
  $$('.sg-fold-head').forEach(head => {
    head.addEventListener('click', () => {
      const fold = head.closest('.sg-fold');
      if (!fold) return;
      const open = fold.classList.toggle('open');
      head.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
  });

  // 音质单选组：选中项写 localStorage，折叠标题显示当前选中项。
  // 网易云：前 6 档为会员音质，未导入网易云 Cookie 时置灰锁定。
  // B站：无 Cookie 仅开放 64k；有 Cookie 开放 64k/132k/192k；大会员 Cookie 开放全部 5 档。
  const NET_VIP_QUALITIES = new Set(['master', 'spatial', 'vivid', 'atmos', 'hires', 'lossless']);
  const BILI_VIP_QUALITIES = new Set(['atmos', 'hires']);
  const BILI_COOKIE_QUALITIES = new Set(['standard', 'high']);
  const NETEASE_VIP_LOCK_TIP = '该音质在导入网易云会员cookie后开放';
  const BILI_COOKIE_LOCK_TIP = '该音质在导入B站cookie后开放';
  const BILI_VIP_LOCK_TIP = '该音质在导入B站大会员cookie后开放';
  const neteaseLockReason = b => (
    NET_VIP_QUALITIES.has(b.dataset.q) && localStorage.getItem('sg_netease_cookie_saved') !== '1'
  ) ? NETEASE_VIP_LOCK_TIP : '';
  const biliLockReason = b => {
    const q = b.dataset.q;
    if (BILI_VIP_QUALITIES.has(q)) {
      return localStorage.getItem('sg_bili_vip') === '1' ? '' : BILI_VIP_LOCK_TIP;
    }
    if (BILI_COOKIE_QUALITIES.has(q)) {
      return localStorage.getItem('sg_cookie_saved') === '1' ? '' : BILI_COOKIE_LOCK_TIP;
    }
    return '';
  };
  const applyQualityGate = (gridId, curId, storeKey, reasonOf) => {
    const grid = document.getElementById(gridId);
    if (!grid) return;
    const options = $$('.sg-qopt', grid);
    options.forEach(b => {
      const reason = reasonOf(b);
      b.classList.toggle('is-locked', !!reason);
      b.setAttribute('aria-disabled', reason ? 'true' : 'false');
      b.dataset.lockTip = reason || '';
    });
    const on = $('.sg-qopt.on', grid);
    if (on && on.classList.contains('is-locked')) {
      const fallback = options.find(b => !b.classList.contains('is-locked'));
      if (fallback) {
        options.forEach(b => b.classList.toggle('on', b === fallback));
        const cur = document.getElementById(curId);
        if (cur) cur.textContent = fallback.textContent.trim();
        if (storeKey) localStorage.setItem(storeKey, fallback.dataset.q || '');
      }
    }
  };
  const applyNeteaseGate = () => applyQualityGate('neteaseQualityGrid', 'neteaseQualityCur', 'sg_netease_quality', neteaseLockReason);
  const setNeteaseVipGate = applyNeteaseGate;
  const applyBiliGate = () => applyQualityGate('biliQualityGrid', 'biliQualityCur', 'sg_bili_quality', biliLockReason);
  function bindQualityGroup(gridId, curId, storeKey, sourceName, gateFn) {
    const grid = document.getElementById(gridId);
    const cur = document.getElementById(curId);
    if (!grid) return;
    const options = $$('.sg-qopt', grid);
    const sync = () => {
      let on = $('.sg-qopt.on', grid);
      if (!on && options.length) {
        on = options.find(b => !b.classList.contains('is-locked')) || options[0];
        on.classList.add('on');
      }
      if (cur && on) cur.textContent = on.textContent.trim();
      if (storeKey && on) localStorage.setItem(storeKey, on.dataset.q || '');
    };
    const saved = storeKey ? localStorage.getItem(storeKey) : '';
    if (saved) {
      const hit = options.find(b => b.dataset.q === saved);
      if (hit) options.forEach(b => b.classList.toggle('on', b === hit));
    }
    if (gateFn) gateFn();
    sync();
    // 用 onclick 赋值：音质档位异步渲染后可再次调用本函数，不叠加监听。
    grid.onclick = e => {
      const b = e.target.closest('.sg-qopt');
      if (!b) return;
      const tip = b.dataset.lockTip || '';
      if (tip) { setStatus(tip); return; }
      options.forEach(x => x.classList.toggle('on', x === b));
      sync();
      setStatus('已切换' + sourceName + '音质：' + b.textContent.trim());
    };
  }
  bindQualityGroup('biliQualityGrid', 'biliQualityCur', 'sg_bili_quality', 'B站', applyBiliGate);
  bindQualityGroup('neteaseQualityGrid', 'neteaseQualityCur', 'sg_netease_quality', '网易云', applyNeteaseGate);

  // 主题切换：写 localStorage；打包后由阶段4落 theme.json
  const themeToggle = $('#themeToggle');
  if (themeToggle) {
    themeToggle.addEventListener('click', e => {
      const b = e.target.closest('button[data-theme-val]');
      if (!b) return;
      const val = b.dataset.themeVal;
      $$('button', themeToggle).forEach(x => x.classList.toggle('on', x === b));
      if (val === 'system') {
        document.documentElement.removeAttribute('data-theme');
      } else {
        document.documentElement.setAttribute('data-theme', val);
      }
      localStorage.setItem('sg_theme', val);
      invokeOutcome('set_theme', { theme: val }, '主题已切换');
    });
    const saved = localStorage.getItem('sg_theme') || 'light';
    $$('button', themeToggle).forEach(x => x.classList.toggle('on', x.dataset.themeVal === saved));
    if (saved !== 'system') document.documentElement.setAttribute('data-theme', saved);
  }

  // 词条：增删上下移 + 恢复默认，全部本地可点
  const wordBox = $('#wordBox');
  const wordInput = $('#wordInput');
  function wordItems() { return wordBox ? $$('.sg-word', wordBox) : []; }
  function renumberWords() {
    wordItems().forEach((item, index) => {
      const num = $('.num', item);
      if (num) num.textContent = String(index + 1);
    });
  }
  function renderWords(list) {
    if (!wordBox) return;
    wordBox.innerHTML = '';
    if (!list.length) {
      const empty = document.createElement('div');
      empty.className = 'sg-word-empty';
      empty.textContent = '出场无预设';
      wordBox.appendChild(empty);
      return;
    }
    list.forEach(w => {
      const d = document.createElement('div');
      d.className = 'sg-word';
      d.dataset.word = w;
      const label = document.createElement('span');
      label.className = 'sg-word-t';
      label.textContent = w;
      const num = document.createElement('span');
      num.className = 'num';
      num.setAttribute('aria-hidden', 'true');
      d.appendChild(label);
      d.appendChild(num);
      wordBox.appendChild(d);
    });
    renumberWords();
  }
  function currentWords() {
    return wordItems().map(x => x.dataset.word !== undefined ? x.dataset.word : x.textContent);
  }
  const saveWords = async okText => {
    const r = await invoke('set_words', { words: currentWords() });
    reportOutcome(r, okText);
    return !!(r && r.ok === true && !isInvokeFailure(r));
  };
  const addWord = async () => {
    if (!wordInput) return;
    const w = wordInput.value.trim();
    if (!w) return;
    renderWords(currentWords().concat([w]));
    wordInput.value = '';
    if (await saveWords('已添加词条：' + w)) setStatus('已添加词条：' + w);
  };
  const addBtn = $('#btnAddWord');
  if (addBtn) addBtn.addEventListener('click', addWord);
  if (wordInput) wordInput.addEventListener('keydown', e => {
    if (e.key === 'Enter') { e.preventDefault(); addWord(); }
  });
  const delBtn = $('#btnDelWord');
  if (delBtn) delBtn.addEventListener('click', async () => {
    const sel = $('.sg-word.on', wordBox || document);
    if (!sel) { setStatus('请先选择要删除的词条'); return; }
    sel.remove();
    renumberWords();
    if (await saveWords('已删除词条')) setStatus('已删除词条');
  });
  const move = dir => async () => {
    const sel = $('.sg-word.on', wordBox || document);
    if (!sel) { setStatus('请先选择词条'); return; }
    const sib = dir < 0 ? sel.previousElementSibling : sel.nextElementSibling;
    if (!sib) return;
    if (dir < 0) wordBox.insertBefore(sel, sib); else wordBox.insertBefore(sib, sel);
    renumberWords();
    await saveWords('词条顺序已保存');
  };
  const up = $('#btnUpWord'); if (up) up.addEventListener('click', move(-1));
  const down = $('#btnDownWord'); if (down) down.addEventListener('click', move(1));
  if (wordBox) wordBox.addEventListener('click', e => {
    const it = e.target.closest('.sg-word');
    if (!it) return;
    $$('.sg-word', wordBox).forEach(x => x.classList.toggle('on', x === it));
  });
  const reset = $('#btnResetWords');
  if (reset) reset.addEventListener('click', async () => {
    renderWords([]);
    if (await saveWords('已恢复默认：出场无预设')) setStatus('已恢复默认：出场无预设');
  });
  // 首次渲染默认词条：出场无预设
  if (wordBox && !wordItems().length) renderWords([]);

  // Cookie 开关：按是否有已保存 cookie 决定；状态提示以现场现读磁盘文件为准（不凭 WebView 缓存）。
  const sw = $('#swCookie');
  const wrap = $('#wrapCookieSw');
  if (sw && wrap) {
    // 磁盘 cookies.txt 未确认前一律禁用；WebView 缓存不作数，由 refreshBiliCookieState 按磁盘结果解锁。
    sw.checked = false;
    sw.disabled = true;
    wrap.classList.add('is-disabled');
    sw.addEventListener('change', async () => {
      if (sw.disabled) return;
      const message = sw.checked ? '已启用 B 站登录态' : '已停用 B 站登录态';
      if (await invokeOutcome('set_cookie_enabled', { enabled: sw.checked }, message)) setStatus(message);
    });
  }
  const cookieStateEl = $('#cookieState');
  const markBiliCookieImported = (message) => {
    localStorage.setItem('sg_cookie_saved', '1');
    localStorage.removeItem('sg_bili_vip');
    applyBiliGate();
    refreshBiliCookieState();
    setStatus(message || '已导入 Cookie');
  };
  // 检测 B站 Cookie 文件与大会员状态：同步开关、磁盘提示与 B站音质分级门禁。
  const refreshBiliCookieState = async () => {
    const cached = localStorage.getItem('sg_cookie_saved') === '1';
    let st = await invoke('bili_cookie_state');
    if (isInvokeFailure(st)) {
      if (cookieStateEl) cookieStateEl.textContent = st.message;
      setStatus(st.message);
      applyBiliGate();
      return;
    }
    if (!st || typeof st !== 'object') {
      if (cookieStateEl) cookieStateEl.textContent = '无法读取程序目录 cookies.txt 状态（未返回状态）';
      applyBiliGate();
      return;
    }
    const has = !!st.hasCookie;
    const probed = st.probeOk !== false;
    const isLogin = !!st.isLogin;
    const uname = typeof st.uname === 'string' ? st.uname.trim() : '';
    const vip = !!st.isVip;
    if (has) localStorage.setItem('sg_cookie_saved', '1'); else localStorage.removeItem('sg_cookie_saved');
    if (vip) localStorage.setItem('sg_bili_vip', '1'); else localStorage.removeItem('sg_bili_vip');
    const valid = has && probed && isLogin;
    if (sw) { sw.checked = valid; sw.disabled = !valid; }
    if (wrap) {
      wrap.classList.toggle('is-disabled', !valid);
      wrap.title = !has ? '未检测到程序目录 cookies.txt，请先导入 B 站 Cookie'
        : (!probed ? '登录态暂无法确认，请稍后重试' : (!isLogin ? 'cookies.txt 登录态已失效，请重新导入 Cookie' : ''));
    }
    if (cookieStateEl) {
      let base;
      if (!has) base = '未检测到程序目录 cookies.txt（以磁盘文件为准）';
      else if (!probed) base = '已检测到程序目录 cookies.txt（登录态/用户名暂无法确认）';
      else if (isLogin && uname) base = '已登录 B站：' + uname + '（cookies.txt 磁盘文件）';
      else if (isLogin) base = '已登录 B站（cookies.txt 磁盘文件，未返回用户名）';
      else base = '已检测到程序目录 cookies.txt（未登录或登录态已失效，请重新导入 Cookie）';
      const mismatch = cached !== has ? '；上次 WebView 缓存与磁盘不一致，已按磁盘状态显示' : '';
      cookieStateEl.textContent = base + mismatch;
    }
    applyBiliGate();
  };
  refreshBiliCookieState();
  // 网易云 Cookie：单独一份文件，绝不与 B 站 cookies.txt 混用。
  const neteaseCookieState = $('#neteaseCookieState');
  if (neteaseCookieState && localStorage.getItem('sg_netease_cookie_saved') === '1') {
    neteaseCookieState.textContent = '已有网易云 Cookie（上次保存的），下载网易云歌曲时使用';
  }
  const closeQr = $('#btnCloseQr');
  if (closeQr) closeQr.addEventListener('click', () => {
    if (typeof stopMultiQr === 'function') stopMultiQr();
    closeModal('dlgQr');
    invokeOutcome('cancel_qr_login', {}, '已取消扫码登录');
  });

  // 其他工具页
  bindById('btnManual', async () => {
    openModal('dlgManual');
    const text = await invoke('read_manual');
    const box = $('#manualBody');
    if (isInvokeFailure(text) || (text && text.ok === false)) {
      const why = (text && text.message) || '使用说明加载失败';
      if (box) box.textContent = why;
      setStatus(why);
      return;
    }
    if (box && typeof text === 'string' && text) box.textContent = text;
    else if (box) box.textContent = '使用说明加载失败（正文为空）';
  });
  bindById('btnCloseManual', () => closeModal('dlgManual'));
  bindById('btnUpdate', async () => {
    const v = await invoke('songgrab_version');
    if (typeof v === 'string' && v.trim()) setStatus('当前版本 ' + v);
    else reportOutcome(v, '版本读取完成');
  });
  bindById('btnDiag', () => invokeOutcome('diag', {}, '诊断完成'));
  bindById('btnExportNeed', () => invokeOutcome('export_need', { outDir: ($('#outDir') || {}).value || '' }, '已导出待补清单'));
  bindById('btnExportMetrics', () => invokeOutcome('export_metrics', { outDir: ($('#outDir') || {}).value || '' }, '已导出故障统计'));
  bindById('btnRetryFailed', async () => {
    const res = await invoke('retry_failed', { outDir: ($('#outDir') || {}).value || '' });
    if (isInvokeFailure(res)) { setStatus((res && res.message) || '重试失败（无返回）'); return; }
    if (typeof res === 'string') { setStatus(res); return; }
    renderDownloadResult(res);
  });
  bindById('btnSaveUrl', () => invokeOutcome('set_update_url', { url: ($('#updateUrl') || {}).value || '' }, '更新源已保存'));
  bindById('btnRestoreCore', () => invokeOutcome('restore_core', {}, '已恢复上次备份的核心'));
  bindById('btnErrorLog', () => invokeOutcome('open_error_log', {}, '已打开报错日志'));
  const verNote = $('#verNote');
  if (verNote) invoke('songgrab_version').then(v => {
    if (typeof v === 'string' && v.trim()) verNote.textContent = '当前版本 ' + v;
    else if ((v && v.ok === false) || isInvokeFailure(v)) verNote.textContent = (v && v.message) || '版本读取失败（无返回）';
  });

  // ---- 多源：9 音源开关 / Cookie 入口 / 5 个扫码源 ----
  const extra = $('#srcExtra');
  const cookieSel = $('#srcCookieSel');
  const qrSel = $('#qrSourceSel');
  const srcPaste = $('#srcCookiePaste');
  const srcState = $('#srcCookieState');
  const multiSources = [];
  (async () => {
    let catalog = null;
    try { catalog = await invoke('source_catalog'); } catch (e) { setStatus('音源目录读取失败：' + String(e)); }
    const list = catalog && Array.isArray(catalog.sources) ? catalog.sources : [];
    list.forEach(x => { if (x.key !== 'bilibili' && x.key !== 'netease') multiSources.push(x); });
    if (extra) extra.innerHTML = multiSources.map(x =>
      '<label class="sg-srcpick"><input type="checkbox" id="sw_' + escapeHtml(x.key) + '"> ' + escapeHtml(x.label) + '</label>').join('');
    // 原生 select 弹层材质无法定制；统一改为 APG combobox 的 listbox 选项。
    fillComboboxList(cookieSel, SOURCE_KEYS.map(k => [k, (SOURCE_LABELS[k] || k) + ' Cookie']));
    if (srcState && catalog && catalog.note) srcState.textContent = '多源 Cookie：未导入；' + catalog.note;

    // 音质补齐：码率区第三组。档位来自后端 sidecar_qualities 的查表结果（不联网），
    // 按 value 取并集；查不到就只留「自动回退」，不伪造档位键。
    // Map 的 value 必须是**对象**：早期版本存字符串再 `{...o}` 展开，会把字符串按字符
    // 拆成 0/1/2… 数字键，label/format/bitrate 全丢，非 auto 档渲染成空白按钮。
    let groups = [];
    try { const r = await invoke('sidecar_qualities'); if (Array.isArray(r)) groups = r; } catch (e) {}
    const grid = document.getElementById('sidecarQualityGrid');
    const note = document.getElementById('sidecarQualityNote');
    const seen = new Map();
    groups.forEach(g => {
      const src = String((g && (g.label || g.source)) || '').trim();
      (g && Array.isArray(g.options) ? g.options : []).forEach(o => {
        const v = String((o && o.value) || '');
        if (!v || v === 'auto') return; // 'auto' 已作为默认项，不重复入表
        const label = String((o && o.label) || v).trim();
        const format = String((o && o.format) || '').trim();
        const bitrate = Number(o && o.bitrate) || 0;
        let entry = seen.get(v);
        if (!entry) {
          entry = { value: v, label, format, bitrate, labels: [] };
          seen.set(v, entry);
        } else {
          // 同名档位取并集时保留首个非空显示名，但不丢其它字段：
          // 先到的源若缺 format/bitrate，后到的源可补齐。
          if (!entry.label) entry.label = label;
          if (!entry.format) entry.format = format;
          if (!entry.bitrate) entry.bitrate = bitrate;
        }
        const alias = src ? src + '：' + label : label;
        if (alias && entry.labels.indexOf(alias) < 0) entry.labels.push(alias);
      });
    });
    const opts = [{ value: 'auto', label: '自动回退（音源阶梯选择）', labels: [] }]
      .concat(Array.from(seen.values()));
    if (grid) grid.innerHTML = opts.map((o, i) =>
      '<button type="button" class="sg-qopt' + (i === 0 ? ' on' : '') + '" data-q="' + escapeHtml(o.value) +
      '"' + (o.labels && o.labels.length > 1 ? ' title="' + escapeHtml(o.labels.join('；')) + '"' : '') +
      '>' + escapeHtml(formatSidecarQualityLabel(o)) + '</button>').join('');
    if (note) note.textContent = seen.size
      ? '档位键取自 ' + groups.filter(g => g && Array.isArray(g.options) && g.options.length).length +
        ' 个多源源表的并集；同名档位显示首个源表名称，悬停可见各源叫法。部分源不支持所选档位时自动回退。'
      : '档位表暂不可用，保持自动回退（不伪造档位）。';
    bindQualityGroup('sidecarQualityGrid', 'sidecarQualityCur', 'sg_sidecar_quality', '多源', null);
  })();
  const clearCacheBtn = $('#btnClearCache');
  if (clearCacheBtn) clearCacheBtn.addEventListener('click', async () => {
    const r = await invoke('clear_account_cache');
    if (r && r.ok) {
      for (const key of ['sg_cookie_saved', 'sg_bili_vip', 'sg_netease_cookie_saved']) localStorage.removeItem(key);
      if (sw) { sw.checked = false; sw.disabled = true; }
      if (wrap) wrap.classList.add('is-disabled');
      if (cookieStateEl) cookieStateEl.textContent = '已清缓存；未检测到程序目录 cookies.txt（以磁盘文件为准）';
      if (neteaseCookieState) neteaseCookieState.textContent = '已清缓存；未导入（可选；导入后可取网易云高品质及以上音质）';
      if (srcState) srcState.textContent = '多源 Cookie：未导入';
      applyBiliGate();
      setNeteaseVipGate();
      setStatus(r.message);
    } else reportOutcome(r, '清缓存');
  });
  fillComboboxList(qrSel, QR_SOURCE_KEYS.map(k => [k, QR_SOURCE_LABELS[k] || k]));

  const importSrcBtn = $('#btnImportSourceCookie');
  if (importSrcBtn) importSrcBtn.addEventListener('click', async () => {
    const source = (cookieSel && cookieSel.dataset.value) || 'bilibili';
    const text = (srcPaste && srcPaste.value) || '';
    let r;
    if (source === 'bilibili') {
      r = text.trim()
        ? await invoke('import_cookie_text', { text })
        : await invoke('import_cookie_file');
      if (r && r.ok) {
        if (srcPaste) srcPaste.value = '';
        markBiliCookieImported(r.message);
      } else reportOutcome(r, 'B站 Cookie 导入');
      return;
    }
    if (source === 'netease') {
      r = text.trim()
        ? await invoke('import_netease_cookie_text', { text })
        : await invoke('import_netease_cookie_file');
      if (r && r.ok) {
        if (srcPaste) srcPaste.value = '';
        localStorage.setItem('sg_netease_cookie_saved', '1');
        setNeteaseVipGate();
        if (neteaseCookieState) neteaseCookieState.textContent = '已导入网易云 Cookie（写入程序目录 netease_cookie.txt）';
        setStatus(r.message || '已导入网易云 Cookie');
      } else reportOutcome(r, '网易云 Cookie 导入');
      return;
    }
    if (!text.trim()) { setStatus('该源请先粘贴 Cookie 内容'); return; }
    r = await invoke('import_source_cookie', { source, text });
    if (r && r.ok) {
      if (srcPaste) srcPaste.value = '';
      if (srcState) srcState.textContent = r.message;
      setStatus(r.message);
    } else reportOutcome(r, '多源 Cookie 导入');
  });

  // 5 个扫码源复用 dlgQr 弹窗，二维码仍由后端本地生成为 data URI。
  let multiQrTimer = null;
  const stopMultiQr = () => { if (multiQrTimer) { clearInterval(multiQrTimer); multiQrTimer = null; } };
  const closeQrMulti = $('#btnCloseQr');
  if (closeQrMulti) closeQrMulti.addEventListener('click', stopMultiQr);
  const multiQrBtn = $('#btnQrLoginMulti');
  if (multiQrBtn) multiQrBtn.addEventListener('click', async () => {
    const source = (qrSel && qrSel.dataset.value) || QR_SOURCE_KEYS[0];
    const title = $('#qrDlgTitle');
    const tip = $('#qrDlgTip');
    if (title) title.textContent = '扫码登录 ' + (QR_SOURCE_LABELS[source] || source);
    if (tip) tip.textContent = '用手机对应 App 扫一扫并确认；二维码由后端本地生成，Cookie 只写本地文件。';
    openModal('dlgQr');
    stopMultiQr();
    const img = $('#qrImg');
    const qrMsg = $('#qrMsg');
    if (img) img.removeAttribute('src');
    if (qrMsg) qrMsg.textContent = '正在获取二维码…';
    let r;
    try { r = await invoke('qr_start_multi', { source }); }
    catch (e) { if (qrMsg) qrMsg.textContent = '二维码获取失败：' + String(e); setStatus('二维码获取失败：' + String(e)); return; }
    if (isInvokeFailure(r) || !r || typeof r !== 'object' || typeof r.image !== 'string' || r.image.indexOf('data:image/png;base64') !== 0) {
      const why = (r && r.message) || '二维码获取失败';
      if (qrMsg) qrMsg.textContent = why;
      setStatus(why);
      return;
    }
    if (img) img.src = r.image;
    if (qrMsg) qrMsg.textContent = r.message || '等待扫码…';
    multiQrTimer = setInterval(async () => {
      let msg;
      try { msg = await invoke('qr_poll_multi', { source, key: r.key }); }
      catch (e) { stopMultiQr(); if (qrMsg) qrMsg.textContent = '轮询失败：' + String(e); return; }
      if (isInvokeFailure(msg)) { stopMultiQr(); if (qrMsg) qrMsg.textContent = msg.message; setStatus(msg.message); return; }
      const text = (typeof msg === 'string') ? msg : (msg && msg.message) || '';
      if (qrMsg) qrMsg.textContent = text;
      if (text.indexOf('登录成功') === 0) {
        stopMultiQr();
        if (srcState) srcState.textContent = '多源 Cookie：' + text;
        setStatus(text);
        closeModal('dlgQr');
      } else if (text.indexOf('二维码已过期') === 0) {
        stopMultiQr();
        setStatus('二维码已过期，请重新获取');
      }
    }, 2000);
  });
}

function bindById(id, fn) { const el = document.getElementById(id); if (el) el.addEventListener('click', fn); }

// 现场现读列表与计数：清空歌单/清空结果后统一调用，保证「共N首」「共N首·成功N」同步归零。
function refreshCounts() {
  const text = ($('#songText') || {}).value || '';
  const songCount = text.split('\n').map(x => x.trim()).filter(Boolean).length;
  const cnt = $('#songsCount');
  if (cnt) cnt.textContent = '共 ' + songCount + ' 首';
  const box = $('#resultBox');
  const itemCount = box ? $$('.sg-resitem', box).length : 0;
  if (itemCount === 0) {
    const sum = $('.sg-summary-text');
    if (sum) sum.innerHTML = '共 0 首 · 成功 0（未命名 0）<br>候选数 0 · 待确认 0 · 失败 0';
    const prog = $('#progress > i');
    if (prog) prog.style.width = '0%';
  }
}

// ---------------------------------------------------------------- 主界面事件
function bindMain() {
  bindFold('btnFoldSongs', 'bodySongs', 'cardSongs', '歌单区');
  bindFold('btnFoldSettings', 'bodySettings', 'cardSettings', '设置区');
  bindFold('btnFoldResult', 'bodyResult', 'cardResult', '结果区');
  const btnSelectAllSources = $('#btnSelectAllSources');
  if (btnSelectAllSources) btnSelectAllSources.addEventListener('click', () => {
    for (const key of SOURCE_KEYS) {
      const box = document.getElementById(key === 'bilibili' ? 'swBili' : key === 'netease' ? 'swNetease' : 'sw_' + key);
      if (box) box.checked = true;
    }
    setStatus('已全选 ' + SOURCE_KEYS.length + ' 个音源');
  });

  bindById('btnBrowse', async () => {
    const r = await invoke('choose_out_dir');
    const el = $('#outDir');
    if (r && r.ok && r.path) {
      if (el) el.value = r.path;
      localStorage.setItem('sg_out_dir', r.path);
      reconcileMetadataRecords(r.path);
      setStatus(r.message || '已选择保存目录');
    }
    else if (typeof r === 'string' && r) {
      if (el) el.value = r;
      localStorage.setItem('sg_out_dir', r);
      reconcileMetadataRecords(r);
      setStatus('已选择保存目录');
    }
    else reportOutcome(r, '选择保存目录');
  });
  bindById('btnOpenOut', () => invokeOutcome('open_out_dir', { outDir: ($('#outDir') || {}).value || '' }, '已打开保存目录'));
  bindById('btnClearSongs', () => { const t = $('#songText'); if (t) t.value = ''; refreshCounts(); setStatus('歌单已清空'); });
  bindById('btnImport', async () => {
    const r = await invoke('import_song_list');
    const el = $('#songText');
    if (r && r.ok && typeof r.text === 'string') { if (el) el.value = r.text; setStatus(r.message || '已导入歌单'); }
    else if (typeof r === 'string' && r) { if (el) el.value = r; setStatus('已导入歌单'); }
    else reportOutcome(r, '导入歌单');
  });
  bindById('btnPaste', async () => {
    try { const t = await navigator.clipboard.readText(); const el = $('#songText'); if (el) el.value = t; setStatus('已粘贴'); }
    catch (e) { setStatus('剪贴板不可用'); }
  });
  bindById('btnTrial', () => doTrial());
  bindById('btnTrial2', () => doTrial());

  const trialItemOfRow = row => {
    const idx = row ? Number(row.dataset.idx) : NaN;
    const items = lastTrial && Array.isArray(lastTrial.items) ? lastTrial.items : [];
    return Number.isInteger(idx) && idx >= 0 && idx < items.length ? items[idx] : null;
  };
  const inputOfRow = row => {
    const item = trialItemOfRow(row);
    return String((row && row.dataset.text) || (item && item.input) || '');
  };
  const songOfCandidate = c => {
    const item = trialItemOfRow(c && c.closest('.sg-resitem'));
    const ci = c ? Number(c.dataset.ci) : NaN;
    return item && Array.isArray(item.candidates) && Number.isInteger(ci) ? item.candidates[ci] || null : null;
  };
  const confirmCandidate = (c, song) => {
    const row = c && c.closest('.sg-resitem');
    const input = inputOfRow(row);
    const target = song || songOfCandidate(c);
    if (!row || !input || !target) return false;
    $$('.sg-cand', row).forEach(x => {
      const on = x === c;
      x.classList.toggle('sg-cand-on', on);
      if (on) { x.dataset.confirmed = '1'; x.style.outline = '2px solid var(--sg-primary)'; }
      else { delete x.dataset.confirmed; x.style.outline = ''; }
    });
    picked[input] = target;
    skipped.delete(input);
    row.classList.add('done');
    return true;
  };
  bindById('btnConfirmAll', () => {
    if (!lastTrial || !Array.isArray(lastTrial.items)) { setStatus('请先试搜，再确认候选'); return; }
    let confirmed = 0;
    $$('.sg-resitem', $('#resultBox') || document).forEach(row => {
      const item = trialItemOfRow(row);
      const input = inputOfRow(row);
      if (!item || !input) return;
      if (picked[input]) { confirmed += 1; row.classList.add('done'); return; }
      const target = $('.sg-cand-on', row) || $('.sg-cand', row);
      if (target && confirmCandidate(target, songOfCandidate(target))) confirmed += 1;
    });
    setStatus(confirmed ? '已确认 ' + confirmed + ' 首；下载时优先使用选中的版本' : '当前没有可确认的候选');
  });
  bindById('btnSkipPending', () => {
    if (!lastTrial || !Array.isArray(lastTrial.items)) { setStatus('请先试搜，再选择要跳过的歌曲'); return; }
    const before = skipped.size;
    $$('.sg-resitem', $('#resultBox') || document).forEach(row => {
      const input = inputOfRow(row);
      if (input && !picked[input]) skipped.add(input);
    });
    const added = skipped.size - before;
    setStatus(added ? '已跳过 ' + added + ' 首未确认歌曲；开始下载时不再处理' : (skipped.size ? '没有新增可跳过的歌曲，已跳过 ' + skipped.size + ' 首' : '没有未确认的歌曲需要跳过'));
  });
  bindById('btnCopyResult', () => copyText('结果', () => ($('#resultBox') || {}).innerText || ''));
  bindById('btnCopyFailed', () => copyText('失败清单', failedListText));
  bindById('btnClearResult', () => {
    const b = $('#resultBox');
    if (b) b.innerHTML = '';
    lastDownload = null;
    lastTrial = null;
    picked = {};
    skipped = new Set();
    refreshCounts();
    setStatus('结果已清空');
  });

  bindById('btnStart', () => doStart());
  bindById('btnStop', () => { const app = $('#app'); if (app) app.classList.remove('downloading'); invokeOutcome('stop_download', {}, '已停止'); });
  bindById('btnPause', () => invokeOutcome('pause_download', {}, '已暂停/继续'));

  // 候选行事件委托：单击选中，再单击确认；右键由下方统一弹出与当前材质一致的应用菜单。
  // 启动惰性对账：恢复上次保存目录；旧版每曲同名 .json 合并进《歌曲元数据记录.json》后清理。
  const outEl = $('#outDir');
  if (outEl && !outEl.value) {
    const savedDir = localStorage.getItem('sg_out_dir') || '';
    if (savedDir) {
      outEl.value = savedDir;
      reconcileMetadataRecords(savedDir);
    }
  }

  const resBox = $('#resultBox');
  if (resBox) {
    resBox.addEventListener('click', async e => {
      const playBtn = e.target.closest('.sg-cand-play');
      if (playBtn) {
        e.preventDefault();
        e.stopPropagation();
        const song = trialCandidateSong(playBtn.closest('.sg-cand'));
        if (!song) { setStatus('找不到这首歌的返回数据，请重新试搜'); return; }
        const api = window.SGPlayer;
        if (!api || typeof api.playSong !== 'function') { setStatus('听歌界面尚未准备好，请稍后重试'); return; }
        try { await api.playSong(song); }
        catch (err) { setStatus('启动播放失败：' + ((err && err.message) || String(err || '未知原因'))); }
        return;
      }
      const c = e.target.closest('.sg-cand');
      if (!c) return;
      if (c.classList.contains('sg-cand-on')) {
        if (!confirmCandidate(c)) { setStatus('该候选缺少歌曲信息，无法确认'); return; }
        setStatus('将下载这首：' + ((c.querySelector('.sg-cand-t') || {}).textContent || ''));
      } else {
        const row = c.closest('.sg-resitem');
        const input = inputOfRow(row);
        if (input) { delete picked[input]; row.classList.remove('done'); }
        $$('.sg-cand', c.parentElement).forEach(x => {
          x.classList.remove('sg-cand-on');
          delete x.dataset.confirmed;
          x.style.outline = '';
        });
        c.classList.add('sg-cand-on');
        c.style.outline = '';
        setStatus('已选中候选，再点击一次确认');
      }
    });
  }
  // 桌面端右键统一走应用自己的菜单：结果卡空白处是结果操作，候选行是歌曲级操作，其他位置屏蔽 WebView 原生菜单。
  const resultCard = $('#cardResult');
  if (resultCard) {
    let contextMenu = null;
    const closeContextMenu = () => {
      if (!contextMenu) return;
      contextMenu.remove();
      contextMenu = null;
      document.removeEventListener('pointerdown', onMenuOutside, true);
      document.removeEventListener('keydown', onMenuKey, true);
      window.removeEventListener('blur', closeContextMenu);
      window.removeEventListener('resize', closeContextMenu);
    };
    function onMenuOutside(e) { if (contextMenu && !contextMenu.contains(e.target)) closeContextMenu(); }
    function onMenuKey(e) {
      if (!contextMenu) return;
      if (e.key === 'Escape') { e.preventDefault(); closeContextMenu(); return; }
      // WAI-ARIA APG menu 模式：Tab 应关闭菜单并让焦点自然移出，不困住键盘用户。
      if (e.key === 'Tab') { closeContextMenu(); return; }
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Home' && e.key !== 'End') return;
      const items = $$('.sg-context-item:not(:disabled)', contextMenu);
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
    const openContextMenu = (id, entries, x, y) => {
      closeContextMenu();
      const m = document.createElement('div');
      m.id = id;
      m.className = 'sg-context-menu';
      m.setAttribute('role', 'menu');
      m.tabIndex = -1;
      entries.forEach(en => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'sg-context-item';
        b.setAttribute('role', 'menuitem');
        b.textContent = en.label;
        if (en.disabled) b.disabled = true;
        b.addEventListener('click', ev => {
          ev.preventDefault();
          ev.stopPropagation();
          const act = en.action;
          closeContextMenu();
          if (act) act();
        });
        m.appendChild(b);
      });
      document.body.appendChild(m);
      const r = m.getBoundingClientRect();
      const vw = document.documentElement.clientWidth || window.innerWidth;
      const vh = document.documentElement.clientHeight || window.innerHeight;
      m.style.left = Math.max(8, Math.min(x, vw - r.width - 8)) + 'px';
      m.style.top = Math.max(8, Math.min(y, vh - r.height - 8)) + 'px';
      contextMenu = m;
      document.addEventListener('pointerdown', onMenuOutside, true);
      document.addEventListener('keydown', onMenuKey, true);
      window.addEventListener('blur', closeContextMenu);
      window.addEventListener('resize', closeContextMenu);
      const first = $$('.sg-context-item:not(:disabled)', m)[0];
      if (first) first.focus({ preventScroll: true });
    };
    const openResultMenu = (x, y) => {
      const actions = [
        ['复制结果', 'btnCopyResult'],
        ['复制失败清单', 'btnCopyFailed'],
        ['清空结果', 'btnClearResult'],
        ['重新试搜', 'btnTrial2'],
      ];
      openContextMenu('sgResultMenu', actions.map(([label, id]) => ({
        label,
        action: () => { const target = $('#' + id); if (target) target.click(); },
      })), x, y);
    };
    const openCandidateMenu = (c, x, y) => {
      const selected = c.classList.contains('sg-cand-on');
      const song = trialCandidateSong(c);
      const platform = song && song.source ? song.source.platform : '';
      const url = song && song.source ? String(song.source.canonical_url || '') : '';
      const entries = [
        { label: '取消选中', disabled: !selected, action: () => {
          c.classList.remove('sg-cand-on');
          delete c.dataset.confirmed;
          c.style.outline = '';
          const item = c.closest('.sg-resitem');
          const input = inputOfRow(item);
          if (input) { delete picked[input]; item.classList.remove('done'); }
          setStatus('已取消候选选择');
        } },
      ];
      if (BILI_PREVIEW_URL_RE.test(url)) entries.push({
        label: '在浏览器中试听此版本',
        action: () => { invokeOutcome('open_bili_preview', { url }, '已在浏览器中打开此版本'); },
      });
      else if (platform && platform !== 'bilibili') entries.push({
        label: '仅 B站 BV 链接可在浏览器试听', disabled: true, action: () => {},
      });
      entries.push({ label: '重新试搜这首歌', action: () => { retryTrialSong(c); } });
      openContextMenu('sgCandidateMenu', entries, x, y);
    };
    resultCard.addEventListener('contextmenu', e => {
      const c = e.target.closest('.sg-cand');
      let x = e.clientX, y = e.clientY;
      if (c) {
        e.preventDefault();
        if (!x && !y) { const r = c.getBoundingClientRect(); x = r.left + 24; y = r.top + 20; }
        openCandidateMenu(c, x, y);
        return;
      }
      e.preventDefault();
      if (e.target.closest('button,input,textarea,select,a,label')) return;
      openResultMenu(x, y);
    });
  }
  const appRoot = $('#app');
  if (appRoot) appRoot.addEventListener('contextmenu', e => {
    if (e.target.closest('input,textarea,select,[contenteditable="true"]')) return;
    e.preventDefault();
  });
}

function copyText(what, getter) {
  const t = getter();
  if (navigator.clipboard) navigator.clipboard.writeText(t).then(() => setStatus('已复制' + what)).catch(() => setStatus('复制失败'));
  else setStatus('复制失败');
}

function buildTrialItem(it, i) {
  const d = document.createElement('div');
  d.className = 'sg-resitem';
  d.dataset.text = it.input || '';
  d.dataset.idx = i;
  const st = it.state || 'failed';
  const cls = st === 'success' ? 'ok' : (st === 'pending' ? 'wait' : 'fail');
  const label = st === 'success' ? '已选' : (st === 'pending' ? '待确认' : '失败');
  const chosen = it.chosen;
  const title = chosen ? (chosen.name + (chosen.artist ? ' — ' + chosen.artist : '')) : (it.input || '');
  const esc = escapeHtml;
  const srcLabel = c => {
    const p = (c.source || {}).platform || '';
    return sourceLabel(p);
  };
  const srcCls = c => {
    const p = (c.source || {}).platform || '';
    return p === 'bilibili' ? ' sg-src-bili' : (p === 'netease' ? ' sg-src-netease' : (p ? ' sg-src-extra' : ''));
  };
  let html = '<div class="sg-reshead"><span class="sg-res-no">' + (i + 1) + '</span>' +
    '<span class="sg-ressong">' + esc(title) + '</span>' +
    '<span class="sg-pill sg-pill-' + cls + '">' + label + '</span></div>';
  if (it.candidates && it.candidates.length) {
    html += '<div class="sg-cands">';
    it.candidates.slice(0, CAND_LIMIT).forEach((c, ci) => {
      const on = st === 'success' && chosen && c.id === chosen.id ? ' sg-cand-on' : '';
      const confirmed = on ? ' data-confirmed="1"' : '';
      const src = srcLabel(c);
      const plays = Number(c.play);
      html += '<div class="sg-cand' + on + '" data-ci="' + ci + '"' + confirmed + '>' +
        '<span class="sg-thumb sg-cand-thumb" aria-hidden="true">' + SG_THUMB_NOTE_SVG + '<img alt="" loading="lazy" decoding="async" draggable="false"></span>' +
        '<div class="sg-cand-body"><div class="sg-cand-l">' +
        (src ? '<span class="sg-src' + srcCls(c) + '">' + esc(src) + '</span>' : '') +
        '<span class="sg-cand-t">' + esc(c.name) + '</span></div>' +
        '<div class="sg-cand-m"><span class="sg-cand-artist">' + esc(c.artist || '') + '</span>' +
        '<span class="sg-cand-count">播放 ' + esc(Number.isFinite(plays) && plays >= 0 ? plays : 0) + '</span></div></div>' +
        '<button type="button" class="sg-btn sg-btn-sm sg-icon-btn sg-cand-play">' + SG_PLAY_ICON_SVG + '</button></div>';
    });
    html += '</div>';
  }
  if (it.note) html += '<div class="sg-resreason">' + esc(it.note) + '</div>';
  d.innerHTML = html;
  $$('.sg-cand', d).forEach(row => {
    const c = it.candidates[Number(row.dataset.ci)];
    if (!c) return;
    const play = $('.sg-cand-play', row);
    const title = String(c.name || c.title || '未命名歌曲');
    const artist = String(c.artist || '');
    const label = '直接播放：' + title + (artist ? ' — ' + artist : '');
    play.setAttribute('aria-label', label);
    play.title = label;
    const src = resultCoverUrl(c.cover);
    if (!src) return;
    const img = $('.sg-cand-thumb img', row);
    img.addEventListener('load', () => img.classList.add('is-loaded'), { once: true });
    img.addEventListener('error', () => img.classList.remove('is-loaded'), { once: true });
    img.src = src;
    if (img.complete && img.naturalWidth > 0) img.classList.add('is-loaded');
  });
  const confirmedCandidate = $('.sg-cand[data-confirmed="1"]', d);
  if (confirmedCandidate) confirmedCandidate.style.outline = '2px solid var(--sg-primary)';
  return d;
}

function updateTrialSummary(res) {
  const sum = $('.sg-summary-text');
  const items = Array.isArray(res.items) ? res.items : [];
  const candCount = items.reduce((n, it) => n + Math.min((it.candidates || []).length, CAND_LIMIT), 0);
  if (sum) sum.innerHTML = '共 ' + res.total + ' 首 · 成功 ' + res.success +
    '<br>候选数 ' + candCount + ' · 待确认 ' + res.pending + ' · 失败 ' + res.failed;
}

async function retryTrialSong(c) {
  if (!c || !lastTrial || !Array.isArray(lastTrial.items)) return;
  const box = $('#resultBox');
  const row = c.closest('.sg-resitem');
  if (!box || !row) return;
  const idx = Number(row.dataset.idx);
  const old = lastTrial.items[idx];
  if (!old) return;
  const input = String(old.input || row.dataset.text || '').trim();
  if (!input) { setStatus('缺少歌名，无法重新试搜'); return; }
  const sources = collectSources();
  setStatus('正在重新试搜：' + input);
  const res = await invoke('trial_dual', { songs: [input], options: sources });
  if (isInvokeFailure(res)) { setStatus(res.message); return; }
  if (!res) { setStatus('重新试搜失败（无返回）'); return; }
  if (!Array.isArray(res.items) || !res.items.length) { setStatus(res.message || '重新试搜未返回结果'); return; }
  if (!lastTrial || !Array.isArray(lastTrial.items) || lastTrial.items[idx] !== old || !row.isConnected) return;
  const item = res.items[0];
  const oldInput = String(row.dataset.text || old.input || input);
  const newInput = String(item.input || input);
  delete picked[oldInput];
  delete picked[newInput];
  skipped.delete(oldInput);
  skipped.delete(newInput);
  lastTrial.items[idx] = item;
  const items = lastTrial.items;
  const success = items.filter(x => x && x.state === 'success').length;
  const pending = items.filter(x => x && x.state === 'pending').length;
  const failed = items.length - success - pending;
  lastTrial.total = items.length;
  lastTrial.success = success;
  lastTrial.pending = pending;
  lastTrial.failed = failed;
  lastTrial.ok = items.length > 0 && failed === 0;
  lastTrial.message = res.message || lastTrial.message || '';
  await ensureResultCoverProxy();
  const newRow = buildTrialItem(item, idx);
  row.replaceWith(newRow);
  if (item.state === 'success' && item.chosen) {
    picked[newRow.dataset.text || newInput] = item.chosen;
    newRow.classList.add('done');
  }
  updateTrialSummary(lastTrial);
  setStatus(res.message || ('已重新试搜：' + input));
}

async function doTrial() {
  const text = ($('#songText') || {}).value || '';
  const songs = text.split('\n').map(x => x.trim()).filter(Boolean);
  setStatus('试搜中…（' + songs.length + ' 首）');
  const box = $('#resultBox');
  if (box) box.innerHTML = '';
  const cnt = $('#songsCount'); if (cnt) cnt.textContent = '共 ' + songs.length + ' 首';
  picked = {};
  skipped = new Set();
  lastTrial = null;
  lastDownload = null;
  const sources = collectSources();
  const res = await invoke('trial_dual', { songs, options: sources });
  if (isInvokeFailure(res) || !res || typeof res !== 'object') {
    refreshCounts();
    setStatus((res && res.message) || '试搜失败（无返回）');
    return;
  }
  await ensureResultCoverProxy();
  lastTrial = res;
  if (box) (res.items || []).forEach((it, i) => {
    box.appendChild(buildTrialItem(it, i));
    if (it.state === 'success' && it.chosen && it.input) picked[it.input] = it.chosen;
  });
  updateTrialSummary(res);
  setStatus(res.message || (res.ok === false ? '试搜失败' : '试搜完成'));
}

async function doStart() {
  const btn = $('#btnStart');
  if (!btn || btn.disabled) return;
  const text = ($('#songText') || {}).value || '';
  const allSongs = text.split('\n').map(x => x.trim()).filter(Boolean);
  if (!allSongs.length) { setStatus('请先填写歌单'); return; }
  const songs = allSongs.filter(x => !skipped.has(x));
  if (!songs.length) { setStatus('歌曲都已跳过，请先在结果中确认或重新试搜'); return; }
  const outDir = ($('#outDir') || {}).value || '';
  if (!outDir.trim()) { setStatus('请先选择保存目录'); return; }
  localStorage.setItem('sg_out_dir', outDir.trim());
  const activeQuality = gridId => {
    const on = $('#' + gridId + ' .sg-qopt.on');
    return on ? (on.dataset.q || '') : '';
  };
  const biliQuality = activeQuality('biliQualityGrid');
  const neteaseQuality = activeQuality('neteaseQualityGrid');
  const sidecarQualityRaw = activeQuality('sidecarQualityGrid');
  const sidecarQuality = sidecarQualityRaw && sidecarQualityRaw !== 'auto' ? sidecarQualityRaw : null;
  const durMin = Number((($('#durMin') || {}).value) || 0);
  const durMax = Number((($('#durMax') || {}).value) || 0);
  const sources = collectSources();
  const picks = Array.from(new Set(songs)).filter(input => picked[input]).map(input => ({ input, song: picked[input] }));
  if (!Object.values(sources).some(Boolean)) { setStatus('请至少勾选一个音源'); return; }
  const skippedCount = allSongs.length - songs.length;
  setStatus('开始下载…（' + songs.length + ' 首' + (skippedCount ? '，跳过 ' + skippedCount + ' 首' : '') + '）');
  const app = $('#app'); if (app) app.classList.add('downloading');
  const stop = $('#btnStop'), pause = $('#btnPause');
  if (stop) stop.disabled = false;
  if (pause) pause.disabled = false;
  const res = await invoke('start_download', { songs, outDir, options: { biliQuality, neteaseQuality, sidecarQuality, durMin, durMax, biliMusic: true, sources }, picks });
  if (app) app.classList.remove('downloading');
  if (stop) stop.disabled = true;
  if (pause) pause.disabled = true;
  if (isInvokeFailure(res) || !res) { setStatus((res && res.message) || '下载失败（无返回）'); return; }
  renderDownloadResult(res);
}

function renderDownloadResult(res) {
  lastDownload = res;
  const box = $('#resultBox');
  if (box) {
    box.innerHTML = '';
    (res.items || []).forEach(it => {
      const d = document.createElement('div');
      d.className = 'sg-resitem';
      const ok = !!it.ok;
      const name = (it.song && it.song.name) ? (it.song.name + (it.song.artist ? ' — ' + it.song.artist : '')) : (it.input || '');
      let html = '<div class="sg-reshead"><span class="sg-ressong">' + escapeHtml(name) + '</span>' +
        '<span class="sg-pill sg-pill-' + (ok ? 'ok' : 'fail') + '">' + (ok ? '成功' : '失败') + '</span></div>';
      if (!ok) {
        const why = it.error || (it.notes || []).join('；') || it.input || '';
        html += '<div class="sg-resreason">' + escapeHtml(why) + '</div>';
      }
      d.innerHTML = html;
      box.appendChild(d);
    });
  }
  const sum = $('.sg-summary-text');
  if (sum) sum.innerHTML = '共 ' + res.total + ' 首 · 成功 ' + res.success +
    '<br>失败 ' + res.failed;
  setStatus(res.message || '下载完成');
}

// ---------------------------------------------------------------- 悬浮球物理（照搬 _BALL_JS）
(function () {
  var BALL_GAP = 8;
  var BALL_GRAVITY = 0.0014;
  var BALL_RESTITUTION = 0.78;
  var BALL_GROUND_FRICTION = 0.0025;
  var BALL_REST_VY = 0.04;
  var BALL_REST_VX = 0.015;
  var BALL_MAX_STEP = 50;
  var BALL_VELOCITY_WINDOW = 150;
  var BALL_VELOCITY_SPAN = 20;
  var BALL_SEGMENT_MIN = 8;
  var BALL_PEAK_WEIGHT = 0.5;
  var BALL_ACCEL_REF = 8000;
  var BALL_ACCEL_GAIN = 0.6;
  var BALL_THROW_MIN = 500;
  var BALL_MAX_SPEED = 3600;

  function softClampSpeed(speed) {
    if (!(speed > 0)) return 0;
    return BALL_MAX_SPEED * (1 - Math.exp(-speed / BALL_MAX_SPEED));
  }
  function throwVelocity(samples, now) {
    var recent = [];
    for (var i = 0; i < samples.length; i++) { if (samples[i].at >= now - BALL_VELOCITY_WINDOW) recent.push(samples[i]); }
    if (recent.length < 2) return { vx: 0, vy: 0 };
    var first = recent[0], last = recent[recent.length - 1];
    var span = Math.max(BALL_VELOCITY_SPAN, last.at - first.at);
    var baseVx = ((last.x - first.x) / span) * 1000;
    var baseVy = ((last.y - first.y) / span) * 1000;
    var baseSpeed = Math.sqrt(baseVx * baseVx + baseVy * baseVy);
    if (baseSpeed < 1e-6) return { vx: 0, vy: 0 };
    var segments = [], px = first.x, py = first.y, pt = first.at;
    for (var j = 1; j < recent.length; j++) {
      var s = recent[j], dt = s.at - pt;
      if (dt < BALL_SEGMENT_MIN) continue;
      segments.push({ speed: (Math.sqrt((s.x - px) * (s.x - px) + (s.y - py) * (s.y - py)) / dt) * 1000, at: s.at });
      px = s.x; py = s.y; pt = s.at;
    }
    var peakSpeed = baseSpeed;
    for (var k = 0; k < segments.length; k++) { if (segments[k].speed > peakSpeed) peakSpeed = segments[k].speed; }
    var accel = 0;
    if (segments.length >= 2) {
      var f = segments[0], l = segments[segments.length - 1];
      accel = (l.speed - f.speed) / Math.max((l.at - f.at) / 1000, BALL_VELOCITY_SPAN / 1000);
    }
    var gain = 1 + Math.min(Math.max(accel, 0) / BALL_ACCEL_REF, 1) * BALL_ACCEL_GAIN;
    var beforeClamp = ((1 - BALL_PEAK_WEIGHT) * baseSpeed + BALL_PEAK_WEIGHT * peakSpeed) * gain;
    var speed = softClampSpeed(beforeClamp);
    if (speed < BALL_THROW_MIN) return { vx: 0, vy: 0 };
    return { vx: (baseVx / baseSpeed) * speed / 1000, vy: (baseVy / baseSpeed) * speed / 1000 };
  }
  function ballStep(state, dt, view) {
    var step = Math.min(Math.max(dt, 0), BALL_MAX_STEP);
    var vx = state.vx, vy = state.vy + BALL_GRAVITY * step;
    var left = state.left + vx * step, top = state.top + vy * step;
    var gap = BALL_GAP, size = view.size;
    var maxLeft = Math.max(gap, view.width - size - gap);
    var maxTop = Math.max(gap, view.height - size - gap);
    var bounced = false;
    if (left < gap) { left = gap; bounced = Math.abs(vx) > 0.12; vx = Math.abs(vx) * BALL_RESTITUTION; }
    else if (left > maxLeft) { left = maxLeft; bounced = Math.abs(vx) > 0.12; vx = -Math.abs(vx) * BALL_RESTITUTION; }
    if (top < gap) { top = gap; bounced = bounced || Math.abs(vy) > 0.12; vy = Math.abs(vy) * BALL_RESTITUTION; }
    else if (top >= maxTop) {
      top = maxTop;
      var impact = Math.abs(vy);
      vx *= Math.max(0, 1 - BALL_GROUND_FRICTION * step);
      if (impact < BALL_REST_VY) vy = 0; else vy = -impact * BALL_RESTITUTION;
      bounced = bounced || impact > 0.12;
    }
    var speed = Math.sqrt(vx * vx + vy * vy);
    var atRest = (top >= maxTop - 1 && Math.abs(vy) < 0.001 && Math.abs(vx) < BALL_REST_VX)
      || (bounced && speed < BALL_REST_VY && Math.abs(vy) < 0.001);
    return { left: left, top: top, vx: vx, vy: vy, bounced: bounced, atRest: atRest };
  }
  // 暴露给断言/测试用
  window.__SG_BALL__ = { softClampSpeed: softClampSpeed, throwVelocity: throwVelocity, ballStep: ballStep, constants: {
    BALL_GAP: BALL_GAP, BALL_GRAVITY: BALL_GRAVITY, BALL_RESTITUTION: BALL_RESTITUTION,
    BALL_GROUND_FRICTION: BALL_GROUND_FRICTION, BALL_REST_VY: BALL_REST_VY, BALL_REST_VX: BALL_REST_VX,
    BALL_MAX_STEP: BALL_MAX_STEP, BALL_VELOCITY_WINDOW: BALL_VELOCITY_WINDOW, BALL_PEAK_WEIGHT: BALL_PEAK_WEIGHT,
    BALL_ACCEL_REF: BALL_ACCEL_REF, BALL_ACCEL_GAIN: BALL_ACCEL_GAIN, BALL_THROW_MIN: BALL_THROW_MIN,
    BALL_MAX_SPEED: BALL_MAX_SPEED } };

  function init() {
    var ball = document.querySelector('.sg-ball');
    if (!ball) { setTimeout(init, 120); return; }
    var knob = ball.querySelector('.sg-ball-knob');
    if (!knob) { setTimeout(init, 120); return; }
    var clickTimer = null, glideFrame = 0, ballSpot = null, ballCaught = false;
    var placed = false, dragFrame = 0, dragPending = null, dragSize = 60;
    function view() { return { width: window.innerWidth, height: window.innerHeight, size: ball.offsetWidth || 60 }; }
    function write(left, top) {
      if (!placed) {
        ball.style.left = '0px'; ball.style.top = '0px';
        ball.style.right = 'auto'; ball.style.bottom = 'auto';
        placed = true;
      }
      ball.style.transform = 'translate3d(' + Math.round(left) + 'px,' + Math.round(top) + 'px,0)';
    }
    function setMotion(on) {
      ball.style.willChange = on ? 'transform' : '';
      if (on) document.documentElement.setAttribute('data-sg-ball-moving', '');
      else document.documentElement.removeAttribute('data-sg-ball-moving');
    }
    function squash(sx) {
      if (typeof knob.animate !== 'function') return;
      if (window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
      knob.animate([{ transform: 'scale(' + sx + ',' + (2 - sx).toFixed(2) + ')' }, { transform: 'scale(1)' }], { duration: 180, easing: 'ease-out' });
    }
    function stopGlide() { if (glideFrame) { cancelAnimationFrame(glideFrame); glideFrame = 0; return true; } return false; }
    function glide(vx, vy) {
      stopGlide();
      if (!(Math.sqrt(vx * vx + vy * vy) >= BALL_THROW_MIN / 1000)) { setMotion(false); return; }
      if (!ballSpot || typeof requestAnimationFrame !== 'function') { setMotion(false); return; }
      var v = view();
      if (!(v.width > 0) || !(v.height > 0)) { setMotion(false); return; }
      setMotion(true);
      var state = { left: ballSpot.left, top: ballSpot.top, vx: vx, vy: vy };
      var last = performance.now();
      function step(now) {
        var dt = Math.min(BALL_MAX_STEP, Math.max(0, now - last)); last = now;
        var next = ballStep(state, dt, v);
        state = { left: next.left, top: next.top, vx: next.vx, vy: next.vy };
        ballSpot = { left: next.left, top: next.top };
        write(next.left, next.top);
        if (next.bounced) squash(1.1);
        if (next.atRest) { glideFrame = 0; setMotion(false); squash(1.06); return; }
        glideFrame = requestAnimationFrame(step);
      }
      glideFrame = requestAnimationFrame(step);
    }
    function startDownload() {
      var btn = ball.querySelector('.sg-ball-start');
      if (btn && !btn.disabled) btn.click();
    }
    knob.addEventListener('pointerdown', function (e) {
      if (e.button !== 0) return;
      if (stopGlide()) ballCaught = true;
      setMotion(false);
      var r = ball.getBoundingClientRect();
      dragSize = r.width || view().size;
      dragPending = null;
      ballSpot = { left: r.left, top: r.top };
      write(r.left, r.top);
      var sx = e.clientX, sy = e.clientY;
      var samples = [{ x: sx, y: sy, at: performance.now() }];
      var moved = false;
      try { knob.setPointerCapture(e.pointerId); } catch (err) {}
      function flushDrag() {
        dragFrame = 0;
        var p = dragPending; dragPending = null;
        if (!p) return;
        ballSpot = { left: p.left, top: p.top };
        write(p.left, p.top);
      }
      function onMove(m) {
        var dx = m.clientX - sx, dy = m.clientY - sy;
        if (!moved && Math.sqrt(dx * dx + dy * dy) < 4) return;
        if (!moved) { moved = true; setMotion(true); }
        samples.push({ x: m.clientX, y: m.clientY, at: performance.now() });
        if (samples.length > 16) samples.shift();
        var vw = window.innerWidth, vh = window.innerHeight;
        var nx = Math.max(BALL_GAP, Math.min(vw - dragSize - BALL_GAP, r.left + dx));
        var ny = Math.max(BALL_GAP, Math.min(vh - dragSize - BALL_GAP, r.top + dy));
        dragPending = { left: nx, top: ny };
        if (typeof requestAnimationFrame !== 'function') { flushDrag(); return; }
        if (!dragFrame) dragFrame = requestAnimationFrame(flushDrag);
      }
      function finish() {
        if (dragFrame) { cancelAnimationFrame(dragFrame); dragFrame = 0; }
        flushDrag();
        dragPending = null;
        knob.removeEventListener('pointermove', onMove);
        knob.removeEventListener('pointerup', finish);
        knob.removeEventListener('pointercancel', finish);
        setMotion(false);
        if (moved) {
          ballCaught = false;
          var vel = throwVelocity(samples, performance.now());
          if (vel.vx || vel.vy) glide(vel.vx, vel.vy);
        } else if (ballCaught) {
          ballCaught = false;
        } else {
          if (clickTimer) { clearTimeout(clickTimer); clickTimer = null; startDownload(); return; }
          clickTimer = setTimeout(function () { ball.classList.toggle('open'); clickTimer = null; }, 230);
        }
      }
      knob.addEventListener('pointermove', onMove);
      knob.addEventListener('pointerup', finish);
      knob.addEventListener('pointercancel', finish);
    });
    document.addEventListener('pointerdown', function (e) {
      if (ball.classList.contains('open') && !ball.contains(e.target)) ball.classList.remove('open');
    });
    window.addEventListener('resize', function () {
      if (!ballSpot) return;
      stopGlide();
      if (dragFrame) { cancelAnimationFrame(dragFrame); dragFrame = 0; }
      dragPending = null;
      setMotion(false);
      var v = view();
      var nx = Math.max(BALL_GAP, Math.min(v.width - v.size - BALL_GAP, ballSpot.left));
      var ny = Math.max(BALL_GAP, Math.min(v.height - v.size - BALL_GAP, ballSpot.top));
      ballSpot = { left: nx, top: ny }; write(nx, ny);
    });
  }
  setTimeout(init, 120);
})();

async function reconcileMetadataRecords(dir) {
  const d = String(dir || '').trim();
  if (!d) { setStatus('请先选择保存目录再对账'); return; }
  const r = await invoke('reconcile_metadata_record', { outDir: d });
  if (isInvokeFailure(r)) { setStatus(r.message); return; }
  if (r && r.ok === false && r.message) { setStatus(r.message); return; }
  if (r && r.ok && r.message && r.message.indexOf('已整理') === 0) setStatus(r.message);
}

// ---------------------------------------------------------------- 启动
document.addEventListener('DOMContentLoaded', () => {
  bindMain();
  bindSettings();
  initIconTooltips();
  const box = $('#manualBody');
  if (box) box.textContent = '肥鱼音乐使用说明：1) 粘贴歌单内容；2) 单击选中候选，再次单击确认；3) 点击开始下载。';
  setStatus('就绪');
});
/* ===========================================================================
   界面材质切换 + 背景壁纸（追加段）
   - 磨砂玻璃＝基础样式；液态玻璃＝SVG 折射材质；云母 MICA＝Fluent 云母、亚克力与烟雾组合；
     棱光 · Rimlit Material＝标准材质 + Vibrancy + 边缘光学（与前三档并列的第 4 档）。
   - 退出某材质时成对移除它注入的 <style>/svg、CSS 变量与监听。
   - 背景壁纸在四种材质下都生效，默认无壁纸；导入图压缩后存 localStorage，透明度 70%。
   - 棱光档不内置、不预设壁纸图片；其材质采样源为应用自带背景或用户自导入的壁纸。
   =========================================================================== */
(() => {
  const NS = 'http://www.w3.org/2000/svg';
  const MATERIAL_KEY = 'sg_material';
  const WALLPAPER_KEY = 'sg_wallpaper';
  const STYLE_ID = 'sg-liquid-material-style';
  const RIMLIT_STYLE_ID = 'sg-rimlit-material-style';
  const WP_STYLE_ID = 'sg-wallpaper-style';
  const SEL = [
    '.sg-top', '.sg-card', '.sg-btn', '.sg-gear', '.sg-ball-knob',
    '.sg-ball-panel', '.sg-fold', '.sg-dlg', '.sg-qopt',
    '.sg-toggle button', '.sg-tab'
  ].join(',');
  const CTX_STYLE_ID = 'sg-context-menu-style';
  const CTX_CSS = `
/* 应用内右键菜单：独立常驻样式，不参与液态折射引擎的逐元素滤镜链；底色、模糊、描边随材质与明暗主题切换。 */
.sg-context-menu{
  --ctx-bg:linear-gradient(180deg,rgba(252,253,255,.90),rgba(240,244,249,.84));
  --ctx-solid-bg:#F4F6FA;
  --ctx-border:rgba(255,255,255,.78);
  --ctx-text:#1B1F24;
  --ctx-shadow:0 18px 44px rgba(15,23,42,.22),0 2px 8px rgba(15,23,42,.10),inset 0 1px 0 rgba(255,255,255,.88);
  --ctx-hover-bg:rgba(0,106,255,.10); --ctx-hover-border:rgba(0,106,255,.18); --ctx-active-bg:rgba(0,106,255,.16);
  position:fixed; left:0; top:0; z-index:10000; box-sizing:border-box;
  display:flex; flex-direction:column; gap:2px; min-width:204px; max-width:min(300px,calc(100vw - 16px));
  margin:0; padding:6px; border:1px solid var(--ctx-border); border-radius:12px;
  background:var(--ctx-bg); color:var(--ctx-text); box-shadow:var(--ctx-shadow);
  -webkit-backdrop-filter:blur(20px) saturate(1.3); backdrop-filter:blur(20px) saturate(1.3);
  color-scheme:light; isolation:isolate; user-select:none; -webkit-user-select:none; outline:none; font-family:inherit;
}
.sg-context-item{
  appearance:none; -webkit-appearance:none; box-sizing:border-box; display:flex; align-items:center; justify-content:flex-start;
  width:100%; min-height:34px; margin:0; padding:7px 12px; border:1px solid transparent; border-radius:8px;
  background:transparent; color:inherit; box-shadow:none; text-shadow:none;
  font:inherit; font-size:13px; font-weight:500; line-height:1.35; letter-spacing:normal; text-align:left; text-transform:none;
  white-space:nowrap; cursor:pointer; outline:none;
  transition:background-color .12s ease,border-color .12s ease;
}
.sg-context-item:hover:not(:disabled), .sg-context-item:focus:not(:disabled){background:var(--ctx-hover-bg);border-color:var(--ctx-hover-border)}
.sg-context-item:active:not(:disabled){background:var(--ctx-active-bg)}
.sg-context-item:disabled{opacity:.42;cursor:not-allowed}
/* 磨砂玻璃：原有的柔和半透明底 + 轻模糊，显式深色。 */
html[data-theme="dark"] .sg-context-menu{
  --ctx-bg:linear-gradient(180deg,rgba(46,52,60,.92),rgba(28,32,38,.90));
  --ctx-solid-bg:#1E2228; --ctx-border:rgba(255,255,255,.14); --ctx-text:#E8EDF4;
  --ctx-shadow:0 20px 48px rgba(0,0,0,.48),0 2px 8px rgba(0,0,0,.22),inset 0 1px 0 rgba(255,255,255,.10);
  --ctx-hover-bg:rgba(120,170,255,.18); --ctx-hover-border:rgba(160,200,255,.22); --ctx-active-bg:rgba(120,170,255,.26);
  color-scheme:dark;
}
/* 液态玻璃：清透的冷色亮面、边缘高光与更明显的饱和模糊，换主题立即换色。 */
html[data-material="liquid"] .sg-context-menu{
  --ctx-bg:linear-gradient(145deg,rgba(255,255,255,.62),rgba(224,240,255,.34) 48%,rgba(255,255,255,.50));
  --ctx-solid-bg:#EDF3FA; --ctx-border:rgba(255,255,255,.78); --ctx-text:#142033;
  --ctx-shadow:0 20px 46px rgba(12,26,52,.26),0 2px 8px rgba(12,26,52,.10),inset 0 1px 0 rgba(255,255,255,.94),inset 0 -1px 0 rgba(255,255,255,.34);
  --ctx-hover-bg:rgba(255,255,255,.54); --ctx-hover-border:rgba(255,255,255,.86); --ctx-active-bg:rgba(255,255,255,.66);
  -webkit-backdrop-filter:blur(24px) saturate(1.5); backdrop-filter:blur(24px) saturate(1.5); color-scheme:light;
}
html[data-theme="dark"][data-material="liquid"] .sg-context-menu{
  --ctx-bg:linear-gradient(145deg,rgba(82,106,138,.66),rgba(24,38,58,.54) 48%,rgba(54,78,112,.60));
  --ctx-solid-bg:#1E2A3A; --ctx-border:rgba(190,215,245,.38); --ctx-text:#EEF4FC;
  --ctx-shadow:0 20px 48px rgba(0,0,0,.48),0 2px 10px rgba(0,0,0,.26),inset 0 1px 0 rgba(225,238,255,.36),inset 0 -1px 0 rgba(160,200,255,.12);
  --ctx-hover-bg:rgba(170,205,255,.20); --ctx-hover-border:rgba(200,225,255,.38); --ctx-active-bg:rgba(170,205,255,.28);
  color-scheme:dark;
}
/* 云母 MICA：菜单属于暂时性浮层，用该主题的 Acrylic（半透明底 + 模糊 + 噪点）；不是把 Mica 主窗口底色硬贴上来。 */
html[data-material="mica"] .sg-context-menu{
  --ctx-bg:linear-gradient(180deg,var(--acrylic-1),var(--acrylic-2));
  --ctx-solid-bg:var(--acrylic-fallback); --ctx-border:var(--acrylic-line); --ctx-text:#162132;
  --ctx-shadow:0 20px 48px rgba(12,20,34,.34),0 2px 8px rgba(12,20,34,.14),inset 0 1px 0 rgba(255,255,255,.55);
  --ctx-hover-bg:rgba(0,106,255,.11); --ctx-hover-border:rgba(0,106,255,.16); --ctx-active-bg:rgba(0,106,255,.18);
  -webkit-backdrop-filter:blur(30px) saturate(1.35); backdrop-filter:blur(30px) saturate(1.35); color-scheme:light;
}
html[data-material="mica"] .sg-context-menu::before{
  content:""; position:absolute; inset:0; z-index:-1; pointer-events:none; border-radius:inherit;
  background-image:var(--acrylic-noise); background-size:120px 120px; opacity:.055; mix-blend-mode:exclusion;
}
html[data-theme="dark"][data-material="mica"] .sg-context-menu{
  --ctx-text:#EDF3FB; --ctx-shadow:0 22px 52px rgba(0,0,0,.50),0 2px 10px rgba(0,0,0,.28),inset 0 1px 0 rgba(220,235,255,.20);
  --ctx-hover-bg:rgba(170,205,255,.20); --ctx-hover-border:rgba(190,215,245,.32); --ctx-active-bg:rgba(170,205,255,.28);
  color-scheme:dark;
}
/* 棱光 · Rimlit Material：菜单用该档的 regular tint、Vibrancy 层级色与方向性边缘光；
   变量由 RIMLIT_CSS 提供，仅在 data-material=rimlit 时生效，不参与折射滤镜链。 */
html[data-material="rimlit"] .sg-context-menu{
  --ctx-bg:linear-gradient(180deg,var(--frame-regular),var(--frame-regular-2));
  --ctx-solid-bg:var(--mat-regular); --ctx-border:var(--vib-edge); --ctx-text:var(--vib-label);
  --ctx-shadow:0 20px 48px rgba(12,20,34,.28),0 2px 8px rgba(12,20,34,.12),inset 0 0 0 .5px var(--rim-line),inset 0 1.6px 2px -1.2px var(--rim-top);
  --ctx-hover-bg:var(--vib-fill); --ctx-hover-border:var(--vib-edge); --ctx-active-bg:var(--vib-fill-2);
  -webkit-backdrop-filter:none; backdrop-filter:none; color-scheme:light;
}
html[data-theme="dark"][data-material="rimlit"] .sg-context-menu{
  --ctx-solid-bg:var(--mat-regular); --ctx-border:var(--vib-edge); --ctx-text:var(--vib-label);
  --ctx-shadow:0 22px 52px rgba(0,0,0,.50),0 2px 10px rgba(0,0,0,.28),inset 0 0 0 .5px var(--rim-line);
  --ctx-hover-bg:var(--vib-fill); --ctx-hover-border:var(--vib-edge); --ctx-active-bg:var(--vib-fill-2);
  color-scheme:dark;
}
@media (prefers-color-scheme:dark){
  html:not([data-theme="light"]):not([data-material]) .sg-context-menu{
    --ctx-bg:linear-gradient(180deg,rgba(46,52,60,.92),rgba(28,32,38,.90));
    --ctx-solid-bg:#1E2228; --ctx-border:rgba(255,255,255,.14); --ctx-text:#E8EDF4;
    --ctx-shadow:0 20px 48px rgba(0,0,0,.48),0 2px 8px rgba(0,0,0,.22),inset 0 1px 0 rgba(255,255,255,.10);
    --ctx-hover-bg:rgba(120,170,255,.18); --ctx-hover-border:rgba(160,200,255,.22); --ctx-active-bg:rgba(120,170,255,.26);
    color-scheme:dark;
  }
  html:not([data-theme="light"]):not([data-theme="dark"])[data-material="liquid"] .sg-context-menu{
    --ctx-bg:linear-gradient(145deg,rgba(82,106,138,.66),rgba(24,38,58,.54) 48%,rgba(54,78,112,.60));
    --ctx-solid-bg:#1E2A3A; --ctx-border:rgba(190,215,245,.38); --ctx-text:#EEF4FC;
    --ctx-shadow:0 20px 48px rgba(0,0,0,.48),0 2px 10px rgba(0,0,0,.26),inset 0 1px 0 rgba(225,238,255,.36),inset 0 -1px 0 rgba(160,200,255,.12);
    --ctx-hover-bg:rgba(170,205,255,.20); --ctx-hover-border:rgba(200,225,255,.38); --ctx-active-bg:rgba(170,205,255,.28);
    color-scheme:dark;
  }
  html:not([data-theme="light"]):not([data-theme="dark"])[data-material="mica"] .sg-context-menu{
    --ctx-text:#EDF3FB; --ctx-shadow:0 22px 52px rgba(0,0,0,.50),0 2px 10px rgba(0,0,0,.28),inset 0 1px 0 rgba(220,235,255,.20);
    --ctx-hover-bg:rgba(170,205,255,.20); --ctx-hover-border:rgba(190,215,245,.32); --ctx-active-bg:rgba(170,205,255,.28);
    color-scheme:dark;
  }
  html:not([data-theme="light"]):not([data-theme="dark"])[data-material="rimlit"] .sg-context-menu{
    --ctx-solid-bg:var(--mat-regular); --ctx-border:var(--vib-edge); --ctx-text:var(--vib-label);
    --ctx-shadow:0 22px 52px rgba(0,0,0,.50),0 2px 10px rgba(0,0,0,.28),inset 0 0 0 .5px var(--rim-line);
    --ctx-hover-bg:var(--vib-fill); --ctx-hover-border:var(--vib-edge); --ctx-active-bg:var(--vib-fill-2);
    color-scheme:dark;
  }
}
/* 无障碍回退：减少透明时退为可读实底；高对比度用系统色，保留焦点/悬停语义。 */
@media (prefers-reduced-transparency:reduce){
  html .sg-context-menu{--ctx-bg:var(--ctx-solid-bg)!important;-webkit-backdrop-filter:none!important;backdrop-filter:none!important}
  html[data-material="mica"] .sg-context-menu::before{display:none}
}
@media (forced-colors:active){
  html .sg-context-menu{background:Canvas!important;color:CanvasText!important;border-color:CanvasText!important;box-shadow:none!important;-webkit-backdrop-filter:none!important;backdrop-filter:none!important;forced-color-adjust:auto}
  html[data-material="mica"] .sg-context-menu::before{display:none}
  html .sg-context-menu .sg-context-item{color:ButtonText;forced-color-adjust:auto}
  html .sg-context-menu .sg-context-item:hover:not(:disabled),html .sg-context-menu .sg-context-item:focus:not(:disabled){background:Highlight;border-color:Highlight;color:HighlightText}
  html .sg-context-menu .sg-context-item:disabled{color:GrayText;opacity:1}
}
@media (prefers-reduced-motion:reduce){
  .sg-context-item{transition:none}
}`;
  function ensureContextMenuStyle() {
    if (document.getElementById(CTX_STYLE_ID)) return;
    const el = document.createElement('style');
    el.id = CTX_STYLE_ID;
    el.textContent = CTX_CSS;
    document.head.appendChild(el);
  }
  ensureContextMenuStyle();
  const MATERIAL_CSS = `/* ===========================================================================
   液态玻璃材质层（追加段；上面 581 行原样保留）
   只覆盖视觉材质：折射引擎、雾层、高光/扫光、玻璃边缘与圆角质感。
   不改尺寸、布局位置、滚动、折叠、弹窗层级(z-index)、display、overflow、字体与文案。
   滤镜链由 main.js 材质引擎按尺寸生成，挂到 --warp-url / --spec / --edge-mask。
   =========================================================================== */
@supports ((backdrop-filter:blur(2px)) or (-webkit-backdrop-filter:blur(2px))){

  /* 1) 折射引擎：blur(0px) 必须写在 url() 前，否则 Chromium 交给滤镜的暗像素以透明形式抵达。
        中心 plateau 恒为中性 128（零位移），只有 bezel 环带发生单调弯折。 */
  html[data-material="liquid"] .sg-top, html[data-material="liquid"] .sg-card, html[data-material="liquid"] .sg-btn, html[data-material="liquid"] .sg-gear, html[data-material="liquid"] .sg-ball-knob, html[data-material="liquid"] .sg-ball-panel, html[data-material="liquid"] .sg-fold,
html[data-material="liquid"] .sg-dlg, html[data-material="liquid"] .sg-qopt, html[data-material="liquid"] .sg-toggle button, html[data-material="liquid"] .sg-tab{
    -webkit-backdrop-filter:blur(0px) var(--warp-url,none);
    backdrop-filter:blur(0px) var(--warp-url,none);
  }
  /* 拖动/惯性滑行帧：只切到轻量磨砂，暂停逐帧 SVG 位移滤镜；停下（data-sg-ball-moving 移除）立即恢复折射。 */
  html[data-material="liquid"][data-sg-ball-moving] :is(.sg-top,.sg-card,.sg-btn,.sg-gear,.sg-ball-knob,.sg-ball-panel,.sg-fold,.sg-dlg,.sg-qopt,.sg-toggle button,.sg-tab){
    -webkit-backdrop-filter:blur(8px) saturate(1.08);
    backdrop-filter:blur(8px) saturate(1.08);
  }
  html[data-material="liquid"][data-sg-ball-moving] .sg-ball-knob{
    -webkit-backdrop-filter:blur(10px) saturate(1.12);
    backdrop-filter:blur(10px) saturate(1.12);
    transition:none;
  }
  html[data-material="liquid"][data-sg-ball-moving] .sg-ball-knob:hover,
  html[data-material="liquid"][data-sg-ball-moving] .sg-ball-knob:hover::before{transform:none}

  /* 2) 容器级玻璃：清掉均匀白填充，中心透亮；无 1px 白边，轮廓交给折射与反射带 */
html[data-material="liquid"] .sg-top, html[data-material="liquid"] .sg-card, html[data-material="liquid"] .sg-ball-panel, html[data-material="liquid"] .sg-fold{
    background:linear-gradient(180deg,rgba(255,255,255,.055),rgba(255,255,255,.015));
    border-color:rgba(255,255,255,.30);
    box-shadow:0 18px 44px -10px rgba(16,18,22,.20),0 4px 14px rgba(16,18,22,.10);
  }
html[data-material="liquid"] .sg-dlg{
    background:linear-gradient(180deg,rgba(255,255,255,.075),rgba(255,255,255,.025))!important;
    border-color:rgba(255,255,255,.34)!important;
    box-shadow:0 24px 60px -12px rgba(16,18,22,.28),0 6px 18px rgba(16,18,22,.14)!important;
  }
html[data-material="liquid"] .sg-fold-body{border-top-color:rgba(255,255,255,.14)}

  /* 3) 控件层：更亮的通透玻璃 + 抬升投影，文字仍在最上层（无 DOM 改动） */
html[data-material="liquid"] .sg-btn{
    background:linear-gradient(180deg,rgba(255,255,255,.11),rgba(255,255,255,.035));
    border-color:rgba(255,255,255,.30);
    box-shadow:0 8px 20px -8px rgba(16,18,22,.30);
  }
  /* 主/危险按钮恢复原有语义底色：追加层后出现，需更高特异性避免被上面覆盖 */
html[data-material="liquid"] .sg-btn.sg-btn-primary{
    background:linear-gradient(180deg,#2E9BFF 0%,var(--sg-primary) 14%,var(--sg-primary-fill) 34%,#0067D5 100%);
    border-color:rgba(255,255,255,.42);
    box-shadow:inset 0 1px 0 rgba(255,255,255,.42),0 0 0 3px var(--sg-primary-soft),0 8px 20px -8px rgba(0,80,180,.45);
  }
html[data-material="liquid"] .sg-btn.sg-btn-danger{
    background:linear-gradient(180deg,rgba(248,230,230,.26),rgba(235,205,205,.08));
    border-color:rgba(255,255,255,.42);
  }
html[data-material="liquid"] .sg-qopt, html[data-material="liquid"] .sg-toggle button{
    background:linear-gradient(180deg,rgba(255,255,255,.10),rgba(255,255,255,.035));
    border-color:rgba(255,255,255,.30);
  }

  /* 4) 装饰层所需的定位上下文（position:relative 不改布局位置） */
html[data-material="liquid"] .sg-card, html[data-material="liquid"] .sg-dlg, html[data-material="liquid"] .sg-fold, html[data-material="liquid"] .sg-ball-knob, html[data-material="liquid"] .sg-qopt, html[data-material="liquid"] .sg-toggle button{position:relative}

  /* 5) 四周反射：specular 贴图按 |n·l| 定向，受光侧强、对侧环境底线；
        用 --edge-mask 裁到边缘环带，中心 alpha 严格 0（中间通透、四周反射）。
        z-index:-1 + pointer-events:none：不遮挡按钮、不改变层级。 */
  html[data-material="liquid"] .sg-top::before, html[data-material="liquid"] .sg-card::before, html[data-material="liquid"] .sg-dlg::before, html[data-material="liquid"] .sg-ball-panel::before, html[data-material="liquid"] .sg-fold::before,
html[data-material="liquid"] .sg-gear::after, html[data-material="liquid"] .sg-ball-knob::after, html[data-material="liquid"] .sg-qopt::after, html[data-material="liquid"] .sg-toggle button::after, html[data-material="liquid"] .sg-tab:not(.on)::after{
    content:"";position:absolute;inset:0;z-index:-1;pointer-events:none;
    border-radius:inherit;opacity:.72;
    background-image:var(--spec);
    background-size:100% 100%;background-repeat:no-repeat;
    -webkit-mask-image:var(--edge-mask);mask-image:var(--edge-mask);
    -webkit-mask-size:100% 100%;mask-size:100% 100%;
  }
html[data-material="liquid"] .sg-tab.on::after{content:"";position:absolute;inset:auto 10px -6px 10px;height:2px;border-radius:2px;background:var(--sg-primary);background-image:none;-webkit-mask-image:none;mask-image:none;opacity:1;z-index:0;pointer-events:none}
html[data-material="liquid"] .sg-ball-knob::after{border-radius:50%}
  /* 雾层/扫光：同样只在环带，不铺满中心，不引入白蒙蒙的雾感 */
html[data-material="liquid"] .sg-top::after, html[data-material="liquid"] .sg-card::after, html[data-material="liquid"] .sg-dlg::after, html[data-material="liquid"] .sg-ball-panel::after, html[data-material="liquid"] .sg-fold::after{
    content:"";position:absolute;inset:0;z-index:-1;pointer-events:none;
    border-radius:inherit;
    background:linear-gradient(115deg,rgba(255,255,255,.10),rgba(255,255,255,0) 46%);
    -webkit-mask-image:var(--edge-mask);mask-image:var(--edge-mask);
    -webkit-mask-size:100% 100%;mask-size:100% 100%;
  }
  /* 按钮沿用原有 ::before 镜面扫光，改为 specular + 定向扫光，仍受边缘遮罩约束 */
html[data-material="liquid"] .sg-btn::before{
  background-image:var(--spec),
      linear-gradient(115deg,rgba(255,255,255,.30),rgba(255,255,255,0) 55%);
    background-size:100% 100%,100% 100%;background-repeat:no-repeat;
    -webkit-mask-image:var(--edge-mask);mask-image:var(--edge-mask);
    -webkit-mask-size:100% 100%;mask-size:100% 100%;
    opacity:.85;
  }
html[data-material="liquid"] .sg-btn-primary::before{
  background-image:var(--spec),
      linear-gradient(115deg,rgba(255,255,255,.36),rgba(255,255,255,0) 52%);
  }

  /* 6) 深色主题：底色更薄、边框更冷、反射更完整；浅色主题保持上面的低反射强度 */
  html[data-material="liquid"][data-theme="dark"] .sg-top,
  html[data-material="liquid"][data-theme="dark"] .sg-card,
  html[data-material="liquid"][data-theme="dark"] .sg-ball-panel,
html[data-material="liquid"][data-theme="dark"] .sg-fold{
    background:linear-gradient(180deg,rgba(190,215,245,.030),rgba(190,215,245,.008));
    border-color:rgba(190,215,245,.14);
    box-shadow:0 18px 44px -10px rgba(0,0,0,.55),0 4px 14px rgba(0,0,0,.32);
  }
html[data-material="liquid"][data-theme="dark"] .sg-dlg{
    background:linear-gradient(180deg,rgba(190,215,245,.045),rgba(190,215,245,.012))!important;
    border-color:rgba(190,215,245,.16)!important;
    box-shadow:0 24px 60px -12px rgba(0,0,0,.62),0 6px 18px rgba(0,0,0,.38)!important;
  }
html[data-material="liquid"][data-theme="dark"] .sg-fold-body{border-top-color:rgba(190,215,245,.10)}
  html[data-material="liquid"][data-theme="dark"] .sg-btn,
  html[data-material="liquid"][data-theme="dark"] .sg-qopt,
html[data-material="liquid"][data-theme="dark"] .sg-toggle button{
    background:linear-gradient(180deg,rgba(190,215,245,.055),rgba(190,215,245,.016));
    border-color:rgba(190,215,245,.14);
  }
  html[data-material="liquid"][data-theme="dark"] .sg-top::before, html[data-material="liquid"][data-theme="dark"] .sg-card::before,
  html[data-material="liquid"][data-theme="dark"] .sg-dlg::before, html[data-material="liquid"][data-theme="dark"] .sg-ball-panel::before,
  html[data-material="liquid"][data-theme="dark"] .sg-fold::before, html[data-material="liquid"][data-theme="dark"] .sg-gear::after,
  html[data-material="liquid"][data-theme="dark"] .sg-ball-knob::after, html[data-material="liquid"][data-theme="dark"] .sg-qopt::after,
html[data-material="liquid"][data-theme="dark"] .sg-toggle button::after, html[data-material="liquid"][data-theme="dark"] .sg-tab::after{opacity:1}




  /* 跟随系统（深色系统偏好）：与 [data-theme="dark"] 同口径，浅色系统走上面的浅色档 */
  @media(prefers-color-scheme:dark){
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-top,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-card,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-ball-panel,
html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-fold{
      background:linear-gradient(180deg,rgba(190,215,245,.030),rgba(190,215,245,.008));
      border-color:rgba(190,215,245,.14);
      box-shadow:0 18px 44px -10px rgba(0,0,0,.55),0 4px 14px rgba(0,0,0,.32);
    }
html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-dlg{
      background:linear-gradient(180deg,rgba(190,215,245,.045),rgba(190,215,245,.012))!important;
      border-color:rgba(190,215,245,.16)!important;
      box-shadow:0 24px 60px -12px rgba(0,0,0,.62),0 6px 18px rgba(0,0,0,.38)!important;
    }
html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-fold-body{border-top-color:rgba(190,215,245,.10)}
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-btn,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-qopt,
html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-toggle button{
      background:linear-gradient(180deg,rgba(190,215,245,.055),rgba(190,215,245,.016));
      border-color:rgba(190,215,245,.14);
    }
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-top::before,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-card::before,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-dlg::before,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-ball-panel::before,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-fold::before,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-gear::after,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-ball-knob::after,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-qopt::after,
  html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-toggle button::after,
html[data-material="liquid"]:not([data-theme="light"]):not([data-theme="dark"]) .sg-tab::after{opacity:1}
  }

  /* 11) 工具按钮成组：贴合内容、不撑满整行；行高与卡片坐标不变 */
html[data-material="liquid"] .sg-tool-grid{display:flex;flex-wrap:wrap;gap:9px}
html[data-material="liquid"] .sg-tool-grid .sg-btn{flex:0 0 auto;min-width:104px;width:auto;padding-left:15px;padding-right:15px}
}`;
  const WP_CSS = 'body::before{content:"";position:fixed;inset:0;z-index:-1;pointer-events:none;opacity:.7;background-image:var(--sg-wallpaper);background-size:cover;background-position:center;background-repeat:no-repeat}';
  /* 云母 MICA：Fluent 四材质配色与深色可读性；只在本模式注入，不改基础样式与原两档材质。 */
  const MICA_CSS = `
:root:root[data-material="mica"]{
  --mica-base:#EEF3F9; --mica-base-alt:#DCE8F5; --mica-neutral:#F3F3F3;
  --mica-solid:#F3F3F3; --mica-alt-solid:#E6E6E6;
  --mica-command:rgba(255,255,255,.46); --mica-content:rgba(255,255,255,.70); --mica-line:rgba(255,255,255,.55);
  --mica-wall-tint:rgba(238,243,249,.28); --mica-wall-idle:rgba(243,243,243,.44);
  --acrylic-1:rgba(249,252,255,.80); --acrylic-2:rgba(230,240,252,.74);
  --acrylic-line:rgba(255,255,255,.62); --acrylic-fallback:#F6F9FC;
  --acrylic-noise:url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='120' height='120'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.9' numOctaves='3' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='120' height='120' filter='url(%23n)' opacity='.5'/%3E%3C/svg%3E");
  --smoke:rgba(0,0,0,.42);
}
:root:root[data-material="mica"][data-theme="dark"]{
  --mica-base:#2A3342; --mica-base-alt:#3A4A60; --mica-neutral:#242424;
  --mica-solid:#272727; --mica-alt-solid:#303030;
  --mica-command:rgba(255,255,255,.055); --mica-content:rgba(255,255,255,.105); --mica-line:rgba(190,215,245,.18);
  --mica-wall-tint:rgba(42,51,66,.34); --mica-wall-idle:rgba(36,36,36,.48);
  --acrylic-1:rgba(44,54,68,.80); --acrylic-2:rgba(30,40,54,.76);
  --acrylic-line:rgba(190,215,245,.20); --acrylic-fallback:#222C3A;
}
@media(prefers-color-scheme:dark){
  :root:root[data-material="mica"]:not([data-theme="light"]){
    --mica-base:#2A3342; --mica-base-alt:#3A4A60; --mica-neutral:#242424;
    --mica-solid:#272727; --mica-alt-solid:#303030;
    --mica-command:rgba(255,255,255,.055); --mica-content:rgba(255,255,255,.105); --mica-line:rgba(190,215,245,.18);
    --mica-wall-tint:rgba(42,51,66,.34); --mica-wall-idle:rgba(36,36,36,.48);
    --acrylic-1:rgba(44,54,68,.80); --acrylic-2:rgba(30,40,54,.76);
    --acrylic-line:rgba(190,215,245,.20); --acrylic-fallback:#222C3A;
  }
}
/* 自定义壁纸激活时，云母的内容卡片与顶栏降低遮盖；明暗两套分开，深色卡片用半透明深底保住白字对比度。 */
:root:root[data-material="mica"][data-wallpaper-active]{
  --mica-content:rgba(255,255,255,.56);
  --mica-command:rgba(255,255,255,.34);
  --mica-base-alt:rgba(220,232,245,.76);
}
:root:root[data-material="mica"][data-theme="dark"][data-wallpaper-active]{
  --mica-content:rgba(24,32,46,.58);
  --mica-command:rgba(255,255,255,.06);
  --mica-base-alt:rgba(42,56,78,.80);
}
@media(prefers-color-scheme:dark){
  :root:root[data-material="mica"]:not([data-theme="light"])[data-wallpaper-active]{
    --mica-content:rgba(24,32,46,.58);
    --mica-command:rgba(255,255,255,.06);
    --mica-base-alt:rgba(42,56,78,.80);
  }
}
/* Mica：不透明窗口基层，铺满并与另外两种材质同宽对齐（不再左右缩进露边）。
   自定义壁纸启用时在基层内用同主题低透明色调叠壁纸，让壁纸真正透得出来。 */
:root:root[data-material="mica"] .sg-shell{
  position:relative; min-height:100%; display:flow-root;
  padding-bottom:20px; background:var(--mica-base);
}
:root:root[data-material="mica"][data-wallpaper-active] .sg-shell{
  background:linear-gradient(180deg,var(--mica-wall-tint),var(--mica-wall-tint)),var(--sg-wallpaper) center/cover no-repeat;
}
:root:root[data-material="mica"][data-window-inactive] .sg-shell{background:var(--mica-neutral)}
:root:root[data-material="mica"][data-window-inactive][data-wallpaper-active] .sg-shell{
  background:linear-gradient(180deg,var(--mica-wall-idle),var(--mica-wall-idle)),var(--sg-wallpaper) center/cover no-repeat;
}
/* 本模式不跑旧液态折射；Mica/Mica Alt 纯合成，Acrylic 只在悬浮球面板与气泡用轻量模糊。 */
:root:root[data-material="mica"] :is(.sg-top,.sg-card,.sg-btn,.sg-gear,.sg-ball-knob,.sg-ball-panel,.sg-fold,.sg-dlg,.sg-qopt,.sg-toggle button,.sg-tab){
  -webkit-backdrop-filter:none; backdrop-filter:none;
}
/* Mica Alt：顶栏命令区。 */
:root:root[data-material="mica"] .sg-top{
  background:linear-gradient(180deg,var(--mica-command),transparent),var(--mica-base-alt);
  border-color:var(--mica-line); box-shadow:0 10px 26px -12px rgba(12,20,34,.28),inset 0 1px 0 rgba(255,255,255,.35);
}
:root:root[data-material="mica"][data-window-inactive] .sg-top{background:linear-gradient(180deg,var(--mica-command),transparent),var(--mica-neutral)}
/* 命令层 → 内容层：低不透明度纯色，不叠模糊。 */
:root:root[data-material="mica"] :is(.sg-card,.sg-fold){
  background:linear-gradient(180deg,var(--mica-content),var(--mica-content)); border-color:var(--mica-line);
  box-shadow:0 10px 28px -14px rgba(12,20,34,.26),inset 0 1px 0 rgba(255,255,255,.40);
}
:root:root[data-material="mica"] .sg-fold-body{border-top-color:var(--mica-line)}
/* 普通控件中性底；排除主按钮/危险按钮/已选/锁定档，保留它们原有的语义高亮。 */
:root:root[data-material="mica"] :is(.sg-btn:not(.sg-btn-primary):not(.sg-btn-danger),.sg-qopt:not(.on):not(.is-locked),.sg-toggle button:not(.on)){
  background:linear-gradient(180deg,rgba(255,255,255,.72),rgba(255,255,255,.46)); border-color:var(--mica-line);
  box-shadow:0 4px 12px -8px rgba(12,20,34,.24);
}
:root:root[data-material="mica"][data-theme="dark"] :is(.sg-btn:not(.sg-btn-primary):not(.sg-btn-danger),.sg-qopt:not(.on):not(.is-locked),.sg-toggle button:not(.on)){
  background:linear-gradient(180deg,rgba(190,215,245,.14),rgba(190,215,245,.07)); border-color:rgba(190,215,245,.28); color:var(--sg-text);
}
:root:root[data-material="mica"] .sg-btn.sg-btn-danger{color:var(--sg-danger)}
:root:root[data-material="mica"][data-theme="dark"] .sg-btn.sg-btn-danger{
  background:linear-gradient(180deg,rgba(248,120,120,.18),rgba(220,90,90,.10)); color:#FFD9D9;
}
/* 清掉液态高光/镜面伪层；语义主/危险按钮保留自己的高光。 */
:root:root[data-material="mica"] :is(.sg-top,.sg-card,.sg-dlg,.sg-ball-panel,.sg-fold)::before,
:root:root[data-material="mica"] :is(.sg-gear,.sg-ball-knob,.sg-qopt,.sg-toggle button,.sg-tab)::after,
:root:root[data-material="mica"] :is(.sg-top,.sg-card,.sg-dlg,.sg-ball-panel,.sg-fold)::after{background-image:none;-webkit-mask-image:none;mask-image:none;opacity:0}
:root:root[data-material="mica"] .sg-btn:not(.sg-btn-primary):not(.sg-btn-danger)::before{
  background-image:linear-gradient(115deg,rgba(255,255,255,.30),rgba(255,255,255,0) 55%);
  -webkit-mask-image:none; mask-image:none; opacity:.85;
}
/* Acrylic：只用于暂时性图面（悬浮球面板、状态气泡）；半透明 tint + 模糊 + 噪点。 */
:root:root[data-material="mica"] .sg-ball-panel{
  position:absolute; background:linear-gradient(180deg,var(--acrylic-1),var(--acrylic-2)); border-color:var(--acrylic-line);
  border-radius:14px 14px 4px 14px; box-shadow:0 24px 54px -14px rgba(12,20,34,.52),inset 0 1px 0 rgba(255,255,255,.45);
  -webkit-backdrop-filter:blur(30px) saturate(1.35); backdrop-filter:blur(30px) saturate(1.35);
}
:root:root[data-material="mica"] .sg-ball-panel::before{
  content:""; position:absolute; inset:0; z-index:-1; pointer-events:none; border-radius:inherit;
  background-image:var(--acrylic-noise); background-size:120px 120px; opacity:.055; mix-blend-mode:exclusion;
}
:root:root[data-material="mica"] .sg-ball-bubble{
  background:linear-gradient(180deg,var(--acrylic-1),var(--acrylic-2)); border:1px solid var(--acrylic-line); color:var(--sg-text);
  -webkit-backdrop-filter:blur(24px) saturate(1.3); backdrop-filter:blur(24px) saturate(1.3);
  box-shadow:0 16px 36px -12px rgba(12,20,34,.45);
}
/* Smoke：模态遮罩恒为半透明黑；对话框本身用实底保证可读。 */
:root:root[data-material="mica"] .sg-modal{background:var(--smoke)}
:root:root[data-material="mica"] .sg-dlg{
  background:linear-gradient(180deg,#FBFDFE,#F1F5FA)!important; border-color:rgba(255,255,255,.72)!important;
  box-shadow:0 32px 72px -16px rgba(0,0,0,.55)!important;
}
:root:root[data-material="mica"][data-theme="dark"] .sg-dlg{
  background:linear-gradient(180deg,#2C3442,#202836)!important; border-color:rgba(190,215,245,.26)!important; color:var(--sg-text)!important;
}
/* 深色：次要文字提亮一档、控件深底亮字、对话框/占位符与文本边缘加对比度。 */
:root:root[data-material="mica"][data-theme="dark"]{--sg-muted:#C6D0DC;--sg-faint:#A3B0C0;--sg-placeholder:rgba(232,238,248,.66)}
:root:root[data-material="mica"][data-theme="dark"] :is(.sg-shell,.sg-top,.sg-card,.sg-fold){color:var(--sg-text)}
:root:root[data-material="mica"][data-theme="dark"] :is(.sg-dlg .q-btn,.sg-dlg-title,.sg-dlg-tip,.sg-dlg label,.sg-dlgrow,.sg-switch){color:var(--sg-text)!important}
:root:root[data-material="mica"][data-theme="dark"] :is(.sg-qopt.is-locked,.sg-qopt.is-locked:hover){color:var(--sg-faint);opacity:.68}
:root:root[data-material="mica"][data-theme="dark"] .sg-switch.is-disabled{opacity:.55}
:root:root[data-material="mica"][data-theme="dark"] .sg-btn:disabled{opacity:.58}
:root:root[data-material="mica"][data-theme="dark"] :is(input,textarea,select){color:var(--sg-text)}
:root:root[data-material="mica"][data-theme="dark"] :is(textarea,input,select){background:rgba(255,255,255,.075);border-color:rgba(190,215,245,.24)}
:root:root[data-material="mica"][data-theme="dark"] ::placeholder,
:root:root[data-material="mica"][data-theme="dark"] :is(input,textarea)::placeholder{color:var(--sg-placeholder);opacity:1}
:root:root[data-material="mica"][data-theme="dark"] :is(.sg-title,.sg-card-head h2,.sg-dlg-title){font-weight:700}
:root:root[data-material="mica"][data-theme="dark"] :is(.sg-sub,.sg-step,.sg-note,.sg-summary,.sg-dlg-tip,.sg-switch,.sg-tab){font-weight:600}
:root:root[data-material="mica"][data-theme="dark"] :is(.sg-title,.sg-card-head h2,.sg-dlg-title,.sg-btn,.sg-tab,.sg-note){text-shadow:0 1px 1px rgba(0,0,0,.55)}
/* 跟随系统深色：同一套修复；显式浅色不受影响。 */
@media(prefers-color-scheme:dark){
  :root:root[data-material="mica"]:not([data-theme="light"]){--sg-muted:#C6D0DC;--sg-faint:#A3B0C0;--sg-placeholder:rgba(232,238,248,.66)}
  :root:root[data-material="mica"]:not([data-theme="light"]) .sg-dlg{
    background:linear-gradient(180deg,#2C3442,#202836)!important; border-color:rgba(190,215,245,.26)!important; color:var(--sg-text)!important;
  }
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(.sg-shell,.sg-top,.sg-card,.sg-fold,.sg-dlg .q-btn,.sg-dlg-title,.sg-dlg-tip,.sg-dlg label,.sg-dlgrow,.sg-switch){color:var(--sg-text)}
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(.sg-qopt.is-locked,.sg-qopt.is-locked:hover){color:var(--sg-faint);opacity:.68}
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(.sg-switch.is-disabled,.sg-btn:disabled){opacity:.55}
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(textarea,input,select){color:var(--sg-text);background:rgba(255,255,255,.075);border-color:rgba(190,215,245,.24)}
  :root:root[data-material="mica"]:not([data-theme="light"]) ::placeholder,
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(input,textarea)::placeholder{color:var(--sg-placeholder);opacity:1}
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(.sg-title,.sg-card-head h2,.sg-dlg-title){font-weight:700}
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(.sg-sub,.sg-step,.sg-note,.sg-summary,.sg-dlg-tip,.sg-switch,.sg-tab){font-weight:600}
  :root:root[data-material="mica"]:not([data-theme="light"]) :is(.sg-title,.sg-card-head h2,.sg-dlg-title,.sg-btn,.sg-tab,.sg-note){text-shadow:0 1px 1px rgba(0,0,0,.55)}
}
/* 官方回退：减少透明/高对比度时退为实色，保留功能可读性。 */
@media(prefers-reduced-transparency:reduce){
  :root:root[data-material="mica"] .sg-shell{background:var(--mica-solid)!important}
  :root:root[data-material="mica"] .sg-top{background:var(--mica-alt-solid)!important}
  :root:root[data-material="mica"] :is(.sg-card,.sg-fold){background:var(--mica-solid)!important}
  :root:root[data-material="mica"] :is(.sg-ball-panel,.sg-ball-bubble){background:var(--acrylic-fallback)!important;-webkit-backdrop-filter:none!important;backdrop-filter:none!important}
  :root:root[data-material="mica"] .sg-ball-panel::before{display:none}
}
@media(forced-colors:active){
  :root:root[data-material="mica"] :is(.sg-shell,.sg-top,.sg-card,.sg-fold,.sg-dlg,.sg-ball-panel,.sg-ball-bubble){background:Canvas!important;border-color:CanvasText!important;box-shadow:none!important;-webkit-backdrop-filter:none!important;backdrop-filter:none!important;forced-color-adjust:auto}
  :root:root[data-material="mica"] .sg-ball-panel::before{display:none}
  :root:root[data-material="mica"] .sg-modal{background:rgba(0,0,0,.42)}
}`;

  /* ---------- 液态玻璃材质引擎（可进入/可退出，成对还原） ---------- */
  /* ---------- 棱光 · Rimlit Material：独立动态注入、退出成对移除 ---------- */
  const RIMLIT_CSS = `/* ===========================================================================
   棱光 · Rimlit Material：标准材质 + Vibrancy + 边缘光学（第 4 种界面材质）
   仅在 data-material="rimlit" 时注入；不内置、不预设任何壁纸资源。
   下面沿用预览稿的设计依据与参数，采样源改为应用自带背景 / 用户自导入壁纸。
   Apple HIG《材质》：「使用标准材质和效果（如 blur、vibrancy 和 blending modes）
   为 Liquid Glass 下方的内容传达结构感」「基于语义和推荐用途选取材质和效果，
   避免基于给界面添加的外观颜色来选择材质或效果」。
   iOS/iPadOS 继续提供 ultraThin / thin / regular / thick 四种标准材质，供「内容层
   中使用以帮助形成视觉差异」；SwiftUI Material 的 blur「不是简单 opacity，而是平台
   特定的混合，像 heavily frosted glass」，且厚度决定背景色透过程度。
   Vibrancy：SwiftUI Material「foreground elements exhibit vibrancy, a context-
   specific blend of the foreground and background colors that improves contrast；
   用 foregroundStyle 设自定义前景样式会关掉 vibrancy（层级样式除外）」；
   UIVibrancyEffectStyle 有 label / secondaryLabel / tertiaryLabel / quaternaryLabel
   与 fill / secondaryFill / tertiaryFill、单级 separator；级别名表示与背景的相对对比度。
   WWDC23 空间 UI：一级用于标准文本、二级用于描述/脚注/字幕，共 3 种模式；
   「虚化效果提升了易读性及材质外观」「稍微加粗字体」「尽量使用系统颜色」。
   =========================================================================== */
:root:root[data-material="rimlit"]{
  /* ① Vibrancy 标签色：层级语义色，不是自定义灰，也不是纯黑纯白。
     默认级对比最高，四级最低；四级只放在 thick 材质（弹窗）上。 */
  --vib-label:#1B2029;
  --vib-secondary:#4C5867;
  --vib-tertiary:#758291;
  --vib-quaternary:#98A4B2;
  --vib-placeholder:rgba(37,45,58,.62);
  /* ② Vibrancy 填充（fill / secondaryFill / tertiaryFill）与单级 separator */
  --vib-fill:rgba(255,255,255,.34);
  --vib-fill-2:rgba(255,255,255,.20);
  --vib-fill-3:rgba(255,255,255,.10);
  --vib-separator:rgba(28,36,48,.16);
  --vib-edge:rgba(255,255,255,.62);
  /* ③ 标准材质厚度分档：tint 按语义选，不按外观颜色选 */
  --mat-thin:rgba(255,255,255,.52);
  --mat-thin-2:rgba(255,255,255,.44);
  --mat-regular:rgba(255,255,255,.70);
  --mat-regular-2:rgba(255,255,255,.62);
  --mat-thick:rgba(250,252,255,.90);
  --mat-thick-2:rgba(244,248,253,.85);
  --mat-solid:#F4F6F9;
  --mat-solid-alt:#EDF1F6;
  --mat-shadow:rgba(18,26,40,.22);
  /* 框型控件 tint：薄、低饱和、亮度保持（luminance-preserving）。
     HIG「较薄的材质半透明效果更强，可通过显示有关背景内容的提醒来帮助用户
     记住环境」「较厚的材质更不透明，可为文本和精细特征提供更好的对比度」。
     社区设计系统：液态玻璃档「白 18%」、磨砂档「白 50%」、浮层比底板更实；
     「液态玻璃的光只在边缘几像素内，大范围的内发光只是往玻璃里混白，就是
     以前那层奶雾」「只堆模糊和不透明度，出来的是灰塑料板」。 */
  --frame-thin:rgba(246,249,253,.22);
  --frame-thin-2:rgba(240,245,251,.26);
  --frame-regular:rgba(244,248,252,.34);
  --frame-regular-2:rgba(238,244,250,.40);
  --frame-thick:rgba(250,252,255,.82);
  --frame-thick-2:rgba(244,248,253,.86);
}
:root:root[data-material="rimlit"][data-theme="dark"]{
  --vib-label:#F2F6FC;
  --vib-secondary:#DCE6F2;
  --vib-tertiary:#B8C8DC;
  --vib-quaternary:#94A6BC;
  --vib-placeholder:rgba(232,239,248,.66);
  --vib-fill:rgba(190,215,245,.14);
  --vib-fill-2:rgba(190,215,245,.09);
  --vib-fill-3:rgba(190,215,245,.045);
  --vib-separator:rgba(190,215,245,.20);
  --vib-edge:rgba(190,215,245,.22);
  --mat-thin:rgba(34,42,55,.62);
  --mat-thin-2:rgba(30,38,50,.56);
  --mat-regular:rgba(40,49,63,.78);
  --mat-regular-2:rgba(34,43,56,.72);
  --mat-thick:rgba(44,54,69,.93);
  --mat-thick-2:rgba(36,45,59,.90);
  --mat-solid:#272E3A;
  --mat-solid-alt:#2C3543;
  --mat-shadow:rgba(0,0,0,.52);
  --frame-thin:rgba(20,26,36,.70);
  --frame-thin-2:rgba(16,22,32,.74);
  --frame-regular:rgba(18,24,34,.80);
  --frame-regular-2:rgba(14,20,30,.84);
  --frame-thick:rgba(26,33,44,.92);
  --frame-thick-2:rgba(20,27,37,.94);
}
@media(prefers-color-scheme:dark){
  :root:root[data-material="rimlit"]:not([data-theme="light"]){
    --vib-label:#F2F6FC;
    --vib-secondary:#DCE6F2;
    --vib-tertiary:#B8C8DC;
    --vib-quaternary:#94A6BC;
    --vib-placeholder:rgba(232,239,248,.66);
    --vib-fill:rgba(190,215,245,.14);
    --vib-fill-2:rgba(190,215,245,.09);
    --vib-fill-3:rgba(190,215,245,.045);
    --vib-separator:rgba(190,215,245,.20);
    --vib-edge:rgba(190,215,245,.22);
    --mat-thin:rgba(34,42,55,.62);
    --mat-thin-2:rgba(30,38,50,.56);
    --mat-regular:rgba(40,49,63,.78);
    --mat-regular-2:rgba(34,43,56,.72);
    --mat-thick:rgba(44,54,69,.93);
    --mat-thick-2:rgba(36,45,59,.90);
    --mat-solid:#272E3A;
    --mat-solid-alt:#2C3543;
    --mat-shadow:rgba(0,0,0,.52);
    --frame-thin:rgba(20,26,36,.70);
    --frame-thin-2:rgba(16,22,32,.74);
    --frame-regular:rgba(18,24,34,.80);
    --frame-regular-2:rgba(14,20,30,.84);
    --frame-thick:rgba(26,33,44,.92);
    --frame-thick-2:rgba(20,27,37,.94);
  }
}

/* 采样源单点定义：默认取应用自带背景；用户通过现有壁纸功能导入时自动取 --sg-wallpaper。
   本材质不内置壁纸图片、不生成壁纸预设按钮，仅复用应用已有的壁纸能力。 */
:root:root[data-material="rimlit"]{--wall:var(--sg-wallpaper, var(--sg-body-bg))}

/* ---------- 采样源说明 ----------
   材质 blur 采样的是应用自带背景（--sg-body-bg），或用户通过现有壁纸功能
   导入的自定义壁纸（--sg-wallpaper）；两者均为 cover + fixed 对齐，不在本材质内
   改 body 背景、不预设任何壁纸。SwiftUI Material：复杂背景上更容易看出材质效果。 */
/* 窗口基层：阻止顶栏 14px 上外边距折叠穿出，消掉垂直 14px 溢出 */
:root:root[data-material="rimlit"] .sg-shell{display:flow-root;padding-bottom:20px}

/* ===========================================================================
   标准材质厚度分级（按语义与推荐用途，不按外观颜色）
   thin   → 顶栏 / 命令区（更透，保留背景上下文）
   regular→ 卡片 / 折叠 / 悬浮球面板（默认，内容层内形成视觉差异）
   thick  → 弹窗（大量文本与精细特征，更不透明以获得更好对比度）
   small  → 按钮 / 音质档 / 页签只用 vibrancy fill，不叠 backdrop-filter，
            对应「不要把一块浅色半透明面叠到另一块上，文字会不可读」。
   =========================================================================== */
:root:root[data-material="rimlit"] .sg-top,
:root:root[data-material="rimlit"] .sg-card,
:root:root[data-material="rimlit"] .sg-fold,
:root:root[data-material="rimlit"] .sg-ball-panel,
:root:root[data-material="rimlit"] .sg-ball-knob,
:root:root[data-material="rimlit"] .sg-dlg,
:root:root[data-material="rimlit"] .sg-gear{
  border-color:var(--vib-edge);
  box-shadow:0 14px 34px -14px var(--mat-shadow),inset 0 1px 0 var(--vib-edge);
}
/* ===========================================================================
   悬于背景上的框型控件：标准材质 + Vibrancy 有机融合
   ---------------------------------------------------------------------------
   融合栈（Apple Materials & Liquid Glass Design Language Reference 的
   「Blur–Vibrancy–Material Stack」）：
     [ 前景内容 ← Vibrancy 作用于此 ]
     [ 材质面   ← blur + tint + blending modes ]
     [ 背景内容 ← 采样源像素 ]
   「Blur defocuses the background, giving the material layer distinctness.
     Vibrancy re-introduces a filtered echo of the background color into the
     foreground layer, creating coherence instead of opacity-flatness.」

   权威口径：
   · Apple HIG《材质》：「使用标准材质和效果（如 blur、vibrancy 和 blending
     modes）为 Liquid Glass 下方的内容传达结构感」「基于语义和推荐用途选取」；
     iOS/iPadOS 继续提供 ultra-thin / thin / regular(默认) / thick 四种标准材质；
     「较厚的材质更不透明，可为文本和其他包含精细特征的元素提供更好的对比度；
     较薄的材质半透明效果更强，可通过显示有关背景内容的提醒来帮助用户记住环境」；
     「一般应避免在 thin 和 ultraThin 材质顶部使用四级，因为对比度过低」；
     separator 只有单一默认虚化级别，「在所有材质上的效果都很理想」。
   · SwiftUI Material：「模糊不是简单 opacity，而是平台特定的混合」；加入材质后
     「前景元素呈现 vibrancy —— 前景与背景色的上下文特定混合，提升对比度」；
     foregroundStyle(_:) 文档：「自定义前景样式会关闭 vibrancy，而应用在默认
     前景上的层级样式不会」——所以前景只用 --vib-* 层级语义色，不硬编码自定义灰。
   · 社区设计系统（可复现数值）：液态玻璃档 blur(5) saturate(185%)
     brightness(1.08) + 白 18% 着色；磨砂档 blur(28) + 白 50%；「浮层比底板
     更实，因为它上面是成列的文字」；「液态玻璃的光只在边缘几像素内，大范围的
     内发光只是往玻璃里混白，就是以前那层奶雾」；用「底板里背景的残留标准差」
     量化厚度（液态玻璃 6~9 / 磨砂 2~3 / 亚克力 1~2.5，三者分得开）。
   · 011 液态玻璃：tint 白 6–22%（按 density 分 4 档）、blur(2px)
     saturate(180%) brightness(1.06)，「让颜色来自背后并保持 vivid 而非 milky」；
     「可读性优先于透明，对比度不足时优先增加着色密度」。
   · Detached《毛玻璃与液态玻璃是怎么做出来的》：「saturate 是基础教程里几乎
     都缺的一项，也是差别最大的一项」，把 180 拉到 100 就是「有没有这一步」。
   · 腾讯云《全兼容毛玻璃》/ GitCode：同图 + background-attachment:fixed 对齐；
     「由于 fixed 背景相对视口定位，伪元素无论被定位在页面何处、尺寸多大，其背景
     与 main 的背景总是完全对齐的」；filter:blur() 作用于副本自身。
   · GitHub WebView2 内嵌面板 issue：自持半透明底板、去掉 backdrop-filter 后
     「卡面下会透出约 12% 的锐利纹理」，亮暗主题文字对比度正常。
   · luminance-preserving tint（pub.dev）：取色相但保持背景感知亮度，防止
     darkening or muddying the scene behind it。

   做法（关键是「混入」而非「覆盖」，三者各司其职不互相洗掉）：
   L0 背景：应用原有背景（或用户导入的自定义壁纸）原样，完全清晰，不动。
   L1 材质面：元素自带「同背景 fixed 对齐的锐利副本」保证立绘清晰与确定性；
     其上一层自持模糊材质（::before 承载同背景副本、小半径 blur + saturate +
     brightness，作用于副本自身），按 thin/regular/thick 以**低权重**混入 ——
     只提供标准材质的厚度语义与色彩 vividness，绝不盖住锐利副本与 tint；
     最上层是薄 luminance-preserving tint 渐变，用 soft-light blending mode
     与材质层融合（对应 HIG 的 blending modes）。全程无 backdrop-filter、
     无不透明 solid 底板、无大范围白色内发光。
   L2 前景：--vib-* 层级语义色（label / secondary / tertiary / quaternary +
     fill / secondaryFill / tertiaryFill + 单级 separator），层级样式不关闭
     vibrancy；四级只出现在 thick 弹窗；易读性靠前景虚化色而非铺白板。
   =========================================================================== */
:root:root[data-material="rimlit"] .sg-top,
:root:root[data-material="rimlit"] .sg-card,
:root:root[data-material="rimlit"] .sg-fold,
:root:root[data-material="rimlit"] .sg-ball-panel,
:root:root[data-material="rimlit"] .sg-dlg,
:root:root[data-material="rimlit"] .sg-guide,
:root:root[data-material="rimlit"] .sg-ball-knob,
:root:root[data-material="rimlit"] .sg-ball-bubble{
  -webkit-backdrop-filter:none;backdrop-filter:none;
  isolation:isolate;
}
/* thin：顶栏 / 指南条 / 悬浮球旋钮 —— 最薄，背景提醒最强 */
:root:root[data-material="rimlit"] .sg-top,
:root:root[data-material="rimlit"] .sg-guide,
:root:root[data-material="rimlit"] .sg-ball-knob{
  --mat-blur:3px;--mat-echo:.08;--mat-sat:1.85;--mat-bright:1.08;
  background-image:
    linear-gradient(160deg,var(--vib-fill-3),transparent 62%),
    linear-gradient(180deg,var(--frame-thin),var(--frame-thin-2)),
    var(--wall);
  background-size:auto,auto,cover;
  background-position:0 0,0 0,center center;
  background-attachment:scroll,scroll,fixed;
  background-repeat:no-repeat,no-repeat,no-repeat;
  background-blend-mode:soft-light,normal,normal;
}
/* regular（默认）：卡片 / 折叠 / 悬浮球面板 */
:root:root[data-material="rimlit"] .sg-card,
:root:root[data-material="rimlit"] .sg-fold,
:root:root[data-material="rimlit"] .sg-ball-panel{
  --mat-blur:6px;--mat-echo:.12;--mat-sat:1.85;--mat-bright:1.08;
  background-image:
    linear-gradient(160deg,var(--vib-fill-3),transparent 60%),
    linear-gradient(180deg,var(--frame-regular),var(--frame-regular-2)),
    var(--wall);
  background-size:auto,auto,cover;
  background-position:0 0,0 0,center center;
  background-attachment:scroll,scroll,fixed;
  background-repeat:no-repeat,no-repeat,no-repeat;
  background-blend-mode:soft-light,normal,normal;
}
/* thick：大量文本的弹窗 —— HIG「较厚的材质更不透明，可为文本和其他包含
   精细特征的元素提供更好的对比度」；社区「浮层比底板更实」。
   原材料用 background 简写 !important，故此处同样带 !important 才能压过。 */
:root:root[data-material="rimlit"] .sg-dlg{
  --mat-blur:14px;--mat-echo:.20;--mat-sat:1.70;--mat-bright:1.05;
  background-image:
    linear-gradient(160deg,var(--vib-fill-3),transparent 60%),
    linear-gradient(180deg,var(--frame-thick),var(--frame-thick-2)),
    var(--wall)!important;
  background-size:auto,auto,cover!important;
  background-position:0 0,0 0,center center!important;
  background-attachment:scroll,scroll,fixed!important;
  background-repeat:no-repeat,no-repeat,no-repeat!important;
  background-blend-mode:soft-light,normal,normal!important;
  border-color:var(--vib-edge)!important;
  box-shadow:0 30px 66px -16px var(--mat-shadow)!important;
}
/* 状态气泡同理，避免它成为唯一一个走 backdrop-filter 的框 */
:root:root[data-material="rimlit"] .sg-ball-bubble{
  --mat-blur:14px;--mat-echo:.20;--mat-sat:1.70;--mat-bright:1.05;
  background-image:
    linear-gradient(160deg,var(--vib-fill-3),transparent 60%),
    linear-gradient(180deg,var(--frame-thick),var(--frame-thick-2)),
    var(--wall);
  background-size:auto,auto,cover;
  background-position:0 0,0 0,center center;
  background-attachment:scroll,scroll,fixed;
  background-repeat:no-repeat,no-repeat,no-repeat;
  background-blend-mode:soft-light,normal,normal;
  color:var(--vib-label);
  border-color:var(--vib-edge);
}
/* 自持模糊材质层：同背景 fixed 对齐副本，filter 作用于副本自身。
   blur 半径按厚度语义分级（3 / 6 / 14px，落在社区液态玻璃 blur(5) 与
   011 blur(2px) 的薄端区间，远离磨砂 blur(28) 的奶雾区）；
   saturate + brightness 让颜色来自背后并保持 vivid 而非 milky；
   低权重 echo 混入，使「残留标准差/高频能量」呈 thin > regular > thick
   分级，同时锐利副本与 tint 完全不被洗掉。 */
:root:root[data-material="rimlit"] .sg-top::before,
:root:root[data-material="rimlit"] .sg-card::before,
:root:root[data-material="rimlit"] .sg-fold::before,
:root:root[data-material="rimlit"] .sg-ball-panel::before,
:root:root[data-material="rimlit"] .sg-dlg::before,
:root:root[data-material="rimlit"] .sg-guide::before,
:root:root[data-material="rimlit"] .sg-ball-knob::after,
:root:root[data-material="rimlit"] .sg-ball-bubble::before{
  content:"";position:absolute;inset:0;z-index:-1;pointer-events:none;
  border-radius:inherit;
  background-image:var(--wall);
  background-size:cover;background-position:center center;
  background-attachment:fixed;background-repeat:no-repeat;
  filter:blur(var(--mat-blur)) saturate(var(--mat-sat)) brightness(var(--mat-bright));
  opacity:var(--mat-echo);
}
:root:root[data-material="rimlit"] .sg-fold-body{border-top-color:var(--vib-separator)}
:root:root[data-material="rimlit"] .sg-dlg-actions{border-top-color:var(--vib-separator)}

/* 指南条：只加圆角与内侧受光，不改 margin、宽高与文字布局。
   社区「液态玻璃的光只在边缘几像素内」，不叠大范围白色柔光。 */
:root:root[data-material="rimlit"] .sg-guide{
  border-radius:10px;
  box-shadow:inset 0 1px 0 var(--vib-edge);
}
:root:root[data-material="rimlit"] .sg-guide-steps{color:var(--vib-secondary)}
/* HIG：「一般应避免在 thin 和 ultraThin 材质顶部使用四级，因为对比度过低」。
   四级只保留给 thick 弹窗里的锁定档；thin 容器（顶栏/指南条/旋钮）内若出现
   四级语义，统一提升到三级，让 vibrancy 层级与材质厚度匹配。 */
:root:root[data-material="rimlit"] .sg-top .sg-qopt.is-locked,
:root:root[data-material="rimlit"] .sg-guide .sg-qopt.is-locked,
:root:root[data-material="rimlit"] .sg-ball-knob .sg-qopt.is-locked{color:var(--vib-tertiary)}

/* 滚边效果代替 1px 分隔线：只在浮层与内容重叠处出现，用渐变遮罩羽化两端。
   社区 web 口径「Use a scroll edge effect, not a divider」。 */
:root:root[data-material="rimlit"] .sg-top::after{
  content:"";position:absolute;left:0;right:0;top:100%;height:10px;
  pointer-events:none;
  background:linear-gradient(180deg,var(--vib-fill-2),transparent);
  -webkit-mask-image:linear-gradient(90deg,transparent,#000 12%,#000 88%,transparent);
  mask-image:linear-gradient(90deg,transparent,#000 12%,#000 88%,transparent);
}

/* ===========================================================================
   Vibrancy：前景层级样式（hierarchical styles）保留 vibrancy
   WWDC23：一级标准文本、二级描述/脚注/字幕；「稍微加粗字体」「标题用粗体」；
   「尽量使用系统颜色而非自定义颜色，它们为了易读性已调试过并动态适配」。
   社区 web：模糊面上用更高对比、稍重字重与微字距，「not flat gray」。
   =========================================================================== */
/* 一级 label */
:root:root[data-material="rimlit"] .sg-title,
:root:root[data-material="rimlit"] .sg-card-head h2,
:root:root[data-material="rimlit"] .sg-dlg-title,
:root:root[data-material="rimlit"] .sg-btn,
:root:root[data-material="rimlit"] .sg-qopt,
:root:root[data-material="rimlit"] .sg-tab,
:root:root[data-material="rimlit"] .sg-switch,
:root:root[data-material="rimlit"] input,
:root:root[data-material="rimlit"] textarea,
:root:root[data-material="rimlit"] select,
:root:root[data-material="rimlit"] .sg-fold-title{
  color:var(--vib-label);
}
:root:root[data-material="rimlit"] .sg-title,
:root:root[data-material="rimlit"] .sg-card-head h2,
:root:root[data-material="rimlit"] .sg-dlg-title{font-weight:700}
:root:root[data-material="rimlit"] .sg-btn,
:root:root[data-material="rimlit"] .sg-qopt,
:root:root[data-material="rimlit"] .sg-tab,
:root:root[data-material="rimlit"] .sg-switch,
:root:root[data-material="rimlit"] .sg-fold-title{font-weight:600}
/* 二级 secondaryLabel：描述、脚注、字幕 */
:root:root[data-material="rimlit"] .sg-sub,
:root:root[data-material="rimlit"] .sg-note,
:root:root[data-material="rimlit"] .sg-summary,
:root:root[data-material="rimlit"] .sg-step,
:root:root[data-material="rimlit"] .sg-dlg-tip,
:root:root[data-material="rimlit"] .sg-fold-cur,
:root:root[data-material="rimlit"] .sg-guide,
:root:root[data-material="rimlit"] .sg-switch{
  color:var(--vib-secondary);
  font-weight:600;
  letter-spacing:.012em;
}
/* 三级 tertiaryLabel：占位符与更次要的提示 */
:root:root[data-material="rimlit"] ::placeholder,
:root:root[data-material="rimlit"] input::placeholder,
:root:root[data-material="rimlit"] textarea::placeholder{
  color:var(--vib-placeholder);
  opacity:1;
}
/* 笔画边缘：不是平铺灰板，靠前景与短硬边阴影提高分离度 */
:root:root[data-material="rimlit"] .sg-title,
:root:root[data-material="rimlit"] .sg-card-head h2,
:root:root[data-material="rimlit"] .sg-dlg-title,
:root:root[data-material="rimlit"] .sg-btn,
:root:root[data-material="rimlit"] .sg-tab,
:root:root[data-material="rimlit"] .sg-note{
  text-shadow:0 1px 1px rgba(255,255,255,.35);
}
:root:root[data-material="rimlit"][data-theme="dark"] .sg-title,
:root:root[data-material="rimlit"][data-theme="dark"] .sg-card-head h2,
:root:root[data-material="rimlit"][data-theme="dark"] .sg-dlg-title,
:root:root[data-material="rimlit"][data-theme="dark"] .sg-btn,
:root:root[data-material="rimlit"][data-theme="dark"] .sg-tab,
:root:root[data-material="rimlit"][data-theme="dark"] .sg-note{
  text-shadow:0 1px 1px rgba(0,0,0,.50);
}

/* ---------- Vibrancy fill 三级：小控件不叠 backdrop-filter ---------- */
:root:root[data-material="rimlit"] .sg-btn,
:root:root[data-material="rimlit"] .sg-gear{
  background:var(--vib-fill);
  border-color:var(--vib-edge);
  -webkit-backdrop-filter:none;backdrop-filter:none;
  box-shadow:inset 0 1px 0 var(--vib-edge),0 4px 12px -8px var(--mat-shadow);
}
:root:root[data-material="rimlit"] .sg-qopt,
:root:root[data-material="rimlit"] .sg-toggle button{
  background:var(--vib-fill-2);
  border-color:var(--vib-separator);
  -webkit-backdrop-filter:none;backdrop-filter:none;
}
:root:root[data-material="rimlit"] .sg-tab{
  background:transparent;
  -webkit-backdrop-filter:none;backdrop-filter:none;
}
:root:root[data-material="rimlit"] .sg-tab:hover{background:var(--vib-fill-3)}
/* 语义色放实底，不放半透明前景（社区「Put color on a solid layer」） */
:root:root[data-material="rimlit"] .sg-btn.sg-btn-primary{
  background:linear-gradient(180deg,#2E9BFF 0%,var(--sg-primary) 14%,var(--sg-primary-fill) 34%,#0067D5 100%);
  border-color:var(--sg-primary-dark);
  color:#fff;
  box-shadow:inset 0 1px 0 rgba(255,255,255,.45),0 0 0 3px var(--sg-primary-soft);
}
:root:root[data-material="rimlit"] .sg-btn.sg-btn-danger{
  background:linear-gradient(180deg,rgba(248,120,120,.24),rgba(220,90,90,.14));
  color:#8E2B2B;
}
:root:root[data-material="rimlit"] .sg-qopt.on{
  color:#fff;
  background:linear-gradient(180deg,#2E9BFF 0%,var(--sg-primary) 14%,var(--sg-primary-fill) 34%,#0067D5 100%);
  border-color:var(--sg-primary-dark);
}
:root:root[data-material="rimlit"] .sg-tab.on{
  color:var(--sg-primary-text);
  background:var(--sg-primary-soft);
  font-weight:700;
}
/* 四级只用在 thick 材质（弹窗）里的锁定档，符合「避免在 thin/ultraThin 上用四级」 */
:root:root[data-material="rimlit"] .sg-qopt.is-locked,
:root:root[data-material="rimlit"] .sg-qopt.is-locked:hover{
  color:var(--vib-quaternary);
  background:var(--vib-fill-3);
  border-color:var(--vib-separator);
  opacity:.82;
  box-shadow:none;
}
:root:root[data-material="rimlit"] .sg-switch.is-disabled{opacity:.60}
:root:root[data-material="rimlit"] .sg-btn:disabled{opacity:.60}

/* 输入区：vibrancy 语义边框与填充，不铺白板 */
:root:root[data-material="rimlit"] textarea,
:root:root[data-material="rimlit"] input,
:root:root[data-material="rimlit"] select{
  background:var(--vib-fill-2);
  border-color:var(--vib-separator);
}
:root:root[data-material="rimlit"] .sg-progress{background:var(--vib-fill-3);border-color:var(--vib-separator)}
:root:root[data-material="rimlit"] .sg-ball-bubble{
  color:var(--vib-label);
  border-color:var(--vib-edge);
  -webkit-backdrop-filter:none;backdrop-filter:none;
}
/* 模态压暗：社区「Dim for a modal task. Pair the surface with a scrim」 */
:root:root[data-material="rimlit"] .sg-modal{background:rgba(12,18,28,.30)}

/* ===========================================================================
   官方回退：材质依赖合成器效果，不可渲染时优雅退为纯色
   社区 web 口径「When the user sets prefers-reduced-transparency: reduce,
   make these surfaces solid」；高对比度模式由系统色接管。
   =========================================================================== */
@media(prefers-reduced-transparency:reduce){
  /* Chrome 118 起把「设置 > 个性化 > 颜色 > 透明效果」映射为本媒体特性。
     Chrome for Developers 与 MDN 的官方示例都只是把 --opacity 从 .5 提到 .95、
     opacity 从 .4 提到 .8 —— 提高不透明度、保留半透明层；Apple HIG 也说材质
     外观会随系统设置改变但仍是材质，iOS 26.1 的 Tinted 是「更不透明但保留设计
     语言」。因此这里只把各档 tint（含框型控件 tint）抬极小一档，自持采样副本、
     vibrancy 层级、滚边效果一律保留，不换成实心纯色板。 */
  :root:root[data-material="rimlit"] .sg-top,
  :root:root[data-material="rimlit"] .sg-guide,
  :root:root[data-material="rimlit"] .sg-ball-knob{--mat-blur:5px;--mat-echo:.11}
  :root:root[data-material="rimlit"] .sg-card,
  :root:root[data-material="rimlit"] .sg-fold,
  :root:root[data-material="rimlit"] .sg-ball-panel{--mat-blur:9px;--mat-echo:.16}
  :root:root[data-material="rimlit"] .sg-dlg,
  :root:root[data-material="rimlit"] .sg-ball-bubble{--mat-blur:18px;--mat-echo:.25}
  :root:root[data-material="rimlit"]{
    --frame-thin:rgba(246,249,253,.30);
    --frame-thin-2:rgba(240,245,251,.34);
    --frame-regular:rgba(244,248,252,.42);
    --frame-regular-2:rgba(238,244,250,.48);
    --frame-thick:rgba(250,252,255,.88);
    --frame-thick-2:rgba(244,248,253,.91);
  }
  :root:root[data-material="rimlit"][data-theme="dark"]{
    --frame-thin:rgba(20,26,36,.76);
    --frame-thin-2:rgba(16,22,32,.80);
    --frame-regular:rgba(18,24,34,.86);
    --frame-regular-2:rgba(14,20,30,.89);
    --frame-thick:rgba(26,33,44,.95);
    --frame-thick-2:rgba(20,27,37,.97);
  }
}
@media(prefers-reduced-transparency:reduce) and (prefers-color-scheme:dark){
  :root:root[data-material="rimlit"]:not([data-theme="light"]){
    --frame-thin:rgba(20,26,36,.76);
    --frame-thin-2:rgba(16,22,32,.80);
    --frame-regular:rgba(18,24,34,.86);
    --frame-regular-2:rgba(14,20,30,.89);
    --frame-thick:rgba(26,33,44,.95);
    --frame-thick-2:rgba(20,27,37,.97);
  }
}
/* 一屏一颗强镜片：悬浮球是最像「玻璃珠」的小控件。design guide
   「One strong lens per screen (hero, player, dock)」；LiquidGlassShadow
   「Reads as a tighter contact on a small control」。只加强它自身边缘，
   不改材质层与其他框，避免整屏到处发光。 */
:root:root[data-material="rimlit"] .sg-ball-knob{
  --rim-hi:rgba(255,255,255,.90);
  --rim-line:rgba(255,255,255,.46);
  --rim-disp-c:rgba(112,196,255,.16);
  --rim-disp-w:rgba(255,186,148,.14);
}
:root:root[data-material="rimlit"][data-theme="dark"] .sg-ball-knob{
  --rim-hi:rgba(232,242,255,.78);
  --rim-line:rgba(214,230,248,.32);
}
@media(prefers-color-scheme:dark){
  :root:root[data-material="rimlit"]:not([data-theme="light"]) .sg-ball-knob{
    --rim-hi:rgba(232,242,255,.78);
    --rim-line:rgba(214,230,248,.32);
  }
}

@media(forced-colors:active){
  :root:root[data-material="rimlit"] .sg-top,
  :root:root[data-material="rimlit"] .sg-card,
  :root:root[data-material="rimlit"] .sg-fold,
  :root:root[data-material="rimlit"] .sg-ball-panel,
  :root:root[data-material="rimlit"] .sg-guide,
  :root:root[data-material="rimlit"] .sg-ball-knob,
  :root:root[data-material="rimlit"] .sg-ball-bubble,
  :root:root[data-material="rimlit"] .sg-dlg,
  :root:root[data-material="rimlit"] .sg-btn,
  :root:root[data-material="rimlit"] .sg-qopt,
  :root:root[data-material="rimlit"] .sg-tab{
    background:Canvas;border-color:CanvasText;color:CanvasText;
    box-shadow:none;-webkit-backdrop-filter:none;backdrop-filter:none;
    forced-color-adjust:auto;
  }
  :root:root[data-material="rimlit"] .sg-top::after{display:none}
  :root:root[data-material="rimlit"] .sg-modal{background:rgba(0,0,0,.42)}
}

/* ===========================================================================
   边缘光学 + 高度阶梯：让「稳但平」的稿子读出玻璃，而不是继续加 tint/blur
   ---------------------------------------------------------------------------
   这次不动 tint、echo、blur 三个量（它们已被收进防奶雾的安全区间），只新增
   一层「边缘几像素 + 双层阴影」的视觉组织层。权威口径：
   · 社区设计系统：「液态玻璃的光只在边缘几像素内，大范围的内发光只是往玻璃里
     混白，就是以前那层奶雾」；「--mat-edge 是一圈 0.5 像素的外轮廓加上内侧的
     受光，--mat-bevel 是液态玻璃的斜面光」；「高度只有两档，所有材质共用：
     --lift-plate 给底板，--lift-float 给浮层，各是一道紧贴的接触阴影加一道
     柔的环境阴影」；「实心 1 像素描边在每张照片上都是同一个颜色，半透明轮廓
     加内高光会跟着背景走」。
   · 011 液态玻璃：Edge 配方「inset 1.5px 1.5px 1px -1px white 95%,
     inset -1.5px -1.5px 1px -1px white 55%, inset 0 0 0 0.5px white 30%,
     0 0 0 0.5px black 6%, 0 6px 24px black 8%」；深底亮字档「a faint inset
     white line on top and a 0.5px dark outline」。
   · 06·边缘折射专题：「暗比亮安全，一条暗压读起来是『厚』，一条亮线读起来是
     『壳』」；四条边偏移必须不对称（上 2px 最弱、左右 4px 更强、下缘加暖色
     反弹），「如果四条完全对称，它就变成一个内描边阴影，一眼假」；
     filter:blur(0.8px) 把截止线从『一条线』变成『一段渐变』；
     mask-image 124° 让同一条边也不均匀，「方向感是摆脱『线』的唯一办法」；
     「边光宽度必须是 1–2px，而元素至少 200px 宽」。
   · SpecularEdge（fenestra-core）：「A directional highlight that wraps the
     whole rounded silhouette, brightest on the edge that faces a fixed light
     (the top) and fading toward the far side」，配一条 faint dark inner
     contact line 构成「double edge」。
   · MacRumors / WWDC 2026：iOS 27「introduced a darkened edge around Liquid
     Glass elements, along with brighter specular highlights」，被明确列为
     「to add greater depth and visual separation」的核心改动。
   · Liquid Glass Optical Physics Spec：Schlick Fresnel（R0≈4.26%，掠射角
     急剧升高）→「razor-sharp luminous specular rim highlight」；Abbe 色散
     「outward perimeter fringe: red/amber +1.2px；inward: cyan/blue -1.2px；
     neutral center: unshifted」。
   · optics v3 lab report：「Dispersion: clear glass only, 0.03 of the shift,
     capped at 0.5 CSS px」「Light: Schlick Fresnel on the outer 3px...
     content-driven」；并明确「uniform highlight / constant additive gleam」
     是 v2 读作 frosted plastic 的原因之一。
   · Liquid Glass — design guide：六层缺一不可，「Rim light 1 px edge, bright
     top-left → dim bottom-right」「Depth soft drop shadow + inner top
     highlight」「If one of them is missing, it looks like 2015 glassmorphism」；
     Figma 配方「Drop shadow 0/10/40 black 22% + 0/2/8 black 12%」。
   · LiquidGlassShadow（liquid_glass_easy）：「Glass with no shadow floats flat
     on the page」，contact shadow 是「soft dark band that hugs the rim and
     pools underneath」，以 multiply 压暗下方而不是铺一层灰；「Reads as a
     tighter contact on a small control, where a full-size halo looks like a
     glow」。
   =========================================================================== */
/* ---------- ① 边缘光学 / 高度阶梯令牌（浅色档） ---------- */
:root:root[data-material="rimlit"]{
  /* double edge：0.5px 内受光 + 0.5px 外暗线（011 / 社区 --mat-edge） */
  --rim-line:rgba(255,255,255,.38);
  --rim-dark:rgba(10,16,28,.26);
  /* 方向性 specular rim：顶亮、下右渐暗（SpecularEdge / design guide） */
  --rim-hi:rgba(255,255,255,.85);
  --rim-hi-2:rgba(255,255,255,.24);
  /* 上缘 1–2px 亮带：design guide「inner top highlight」/ SpecularEdge
     「layered over the flat highlight_top bar on glass」，只在顶缘可见 */
  --rim-top:rgba(255,255,255,.78);
  /* 非对称暗压与下缘暖反弹（06 专题） */
  --rim-shade:rgba(14,20,30,.22);
  --rim-bounce:rgba(255,226,196,.08);
  /* 极克制色散：外暖内青，仅边缘 1–2px、alpha ≤ .10（Abbe / optics v3） */
  --rim-disp-w:rgba(255,186,148,.16);
  --rim-disp-c:rgba(112,196,255,.18);
  /* 高度两档：紧贴接触阴影 + 柔环境阴影（社区 --lift-* / design guide） */
  --lift-plate:0 2px 8px -4px rgba(10,16,28,.34),0 16px 42px -16px var(--mat-shadow);
  --lift-float:0 3px 10px -4px rgba(10,16,28,.42),0 32px 70px -18px var(--mat-shadow);
}
/* ---------- ② 深色档 / 跟随系统深色 ---------- */
:root:root[data-material="rimlit"][data-theme="dark"]{
  --rim-line:rgba(214,230,248,.26);
  --rim-dark:rgba(0,0,0,.40);
  --rim-hi:rgba(232,242,255,.72);
  --rim-hi-2:rgba(232,242,255,.16);
  --rim-shade:rgba(0,0,0,.22);
  --rim-bounce:rgba(255,226,196,.06);
  --rim-disp-w:rgba(255,186,148,.13);
  --rim-disp-c:rgba(112,196,255,.15);
  --lift-plate:0 2px 8px -4px rgba(0,0,0,.50),0 18px 46px -16px var(--mat-shadow);
  --lift-float:0 3px 10px -4px rgba(0,0,0,.56),0 34px 74px -18px var(--mat-shadow);
}
@media(prefers-color-scheme:dark){
  :root:root[data-material="rimlit"]:not([data-theme="light"]){
    --rim-line:rgba(214,230,248,.26);
    --rim-dark:rgba(0,0,0,.40);
    --rim-hi:rgba(232,242,255,.72);
    --rim-hi-2:rgba(232,242,255,.16);
    --rim-top:rgba(232,242,255,.66);
    --rim-top:rgba(232,242,255,.66);
    --rim-shade:rgba(0,0,0,.22);
    --rim-bounce:rgba(255,226,196,.06);
    --rim-disp-w:rgba(255,186,148,.13);
    --rim-disp-c:rgba(112,196,255,.15);
    --lift-plate:0 2px 8px -4px rgba(0,0,0,.50),0 18px 46px -16px var(--mat-shadow);
    --lift-float:0 3px 10px -4px rgba(0,0,0,.56),0 34px 74px -18px var(--mat-shadow);
  }
}

/* ---------- ③ 高度阶梯 + 非对称暗压：落在元素自身 box-shadow ----------
   只在「边缘几像素」与「框外接触带」作画，中心立绘零改动。
   底板档 plate：顶栏 / 指南条 / 卡片 / 折叠；浮层档 float：面板 / 弹窗 /
   气泡 / 旋钮。两档共用同一套边缘光学，只有高度不同（社区口径）。 */
:root:root[data-material="rimlit"] .sg-top,
:root:root[data-material="rimlit"] .sg-guide,
:root:root[data-material="rimlit"] .sg-card,
:root:root[data-material="rimlit"] .sg-fold{
  box-shadow:
    inset 0 0 0 .5px var(--rim-line),
    0 0 0 .5px var(--rim-dark),
    inset 0 2px 7px -5px var(--rim-shade),
    inset 4px 0 10px -8px var(--rim-shade),
    inset -4px 0 10px -8px var(--rim-shade),
    inset 0 -2px 8px -6px var(--rim-bounce),
    var(--lift-plate);
}
:root:root[data-material="rimlit"] .sg-ball-panel,
:root:root[data-material="rimlit"] .sg-dlg,
:root:root[data-material="rimlit"] .sg-ball-bubble,
:root:root[data-material="rimlit"] .sg-ball-knob{
  box-shadow:
    inset 0 0 0 .5px var(--rim-line),
    0 0 0 .5px var(--rim-dark),
    inset 0 2px 7px -5px var(--rim-shade),
    inset 4px 0 10px -8px var(--rim-shade),
    inset -4px 0 10px -8px var(--rim-shade),
    inset 0 -2px 8px -6px var(--rim-bounce),
    var(--lift-float)!important;
}

/* ---------- ④ 方向性 specular rim + 极克制色散 ----------
   ::after 只在边缘有像素：inset box-shadow 天然不触碰中心；blur(.8px)
   柔化截止线；124° mask 让同一条边也不均匀，产生方向感。
   .sg-top::after 已被滚边效果占用、.sg-ball-knob::after 已被材质层占用，
   这两类元素只用上面的元素级边缘配方，不再叠伪元素。 */
:root:root[data-material="rimlit"] .sg-guide::after,
:root:root[data-material="rimlit"] .sg-card::after,
:root:root[data-material="rimlit"] .sg-fold::after,
:root:root[data-material="rimlit"] .sg-ball-panel::after,
:root:root[data-material="rimlit"] .sg-dlg::after,
:root:root[data-material="rimlit"] .sg-ball-bubble::after{
  content:"";position:absolute;inset:0;z-index:2;pointer-events:none;
  border-radius:inherit;
  box-shadow:
    inset 0 1.6px 2px -1.2px var(--rim-top),
    inset 1.5px 1.5px 1px -1px var(--rim-hi),
    inset -1.5px -1.5px 1px -1px var(--rim-hi-2),
    inset 0 -1.2px 2.5px -1.5px var(--rim-disp-c),
    inset 0 1.2px 2.5px -1.5px var(--rim-disp-w);
  filter:blur(.8px);
  -webkit-mask-image:linear-gradient(124deg,#000 0%,rgba(0,0,0,.70) 30%,rgba(0,0,0,.14) 74%,rgba(0,0,0,.34) 100%);
  mask-image:linear-gradient(124deg,#000 0%,rgba(0,0,0,.70) 30%,rgba(0,0,0,.14) 74%,rgba(0,0,0,.34) 100%);
}

/* ---------- ⑤ 系统回退 ----------
   reduce：材质更不透明、边缘光学更克制，色散归零（HIG / MDN「more opaque」，
   optics v3「dispersion: clear glass only」）。
   forced-colors：系统色接管，边缘光学与高度阶梯全部停用。 */
@media(prefers-reduced-transparency:reduce){
  :root:root[data-material="rimlit"]{
    --rim-hi:rgba(255,255,255,.38);
    --rim-hi-2:rgba(255,255,255,.10);
    --rim-top:rgba(255,255,255,.30);
    --rim-top:rgba(255,255,255,.30);
    --rim-line:rgba(255,255,255,.22);
    --rim-dark:rgba(10,16,28,.20);
    --rim-disp-w:transparent;--rim-disp-c:transparent;
  }
  :root:root[data-material="rimlit"][data-theme="dark"]{
    --rim-top:rgba(232,242,255,.24);
    --rim-hi:rgba(232,242,255,.30);
    --rim-hi-2:rgba(232,242,255,.08);
    --rim-top:rgba(232,242,255,.24);
    --rim-line:rgba(214,230,248,.14);
    --rim-dark:rgba(0,0,0,.42);
    --rim-disp-w:transparent;--rim-disp-c:transparent;
  }
}
@media(prefers-reduced-transparency:reduce) and (prefers-color-scheme:dark){
  :root:root[data-material="rimlit"]:not([data-theme="light"]){
    --rim-top:rgba(232,242,255,.24);
    --rim-hi:rgba(232,242,255,.30);
    --rim-hi-2:rgba(232,242,255,.08);
    --rim-top:rgba(232,242,255,.24);
    --rim-line:rgba(214,230,248,.14);
    --rim-dark:rgba(0,0,0,.42);
    --rim-disp-w:transparent;--rim-disp-c:transparent;
  }
}
@media(forced-colors:active){
  :root:root[data-material="rimlit"] .sg-top,
  :root:root[data-material="rimlit"] .sg-guide,
  :root:root[data-material="rimlit"] .sg-card,
  :root:root[data-material="rimlit"] .sg-fold,
  :root:root[data-material="rimlit"] .sg-ball-panel,
  :root:root[data-material="rimlit"] .sg-dlg,
  :root:root[data-material="rimlit"] .sg-ball-bubble,
  :root:root[data-material="rimlit"] .sg-ball-knob{box-shadow:none!important}
  :root:root[data-material="rimlit"] .sg-guide::after,
  :root:root[data-material="rimlit"] .sg-card::after,
  :root:root[data-material="rimlit"] .sg-fold::after,
  :root:root[data-material="rimlit"] .sg-ball-panel::after,
  :root:root[data-material="rimlit"] .sg-dlg::after,
  :root:root[data-material="rimlit"] .sg-ball-bubble::after{display:none}
}

/* ===========================================================================
   设置框对齐修复：把伪元素的包含块锁回控件自身
   ---------------------------------------------------------------------------
   症状：浅色材质设置框的亮边、暗压、材质层没有跟弹窗边框对齐。
   根因（CDP 实测）：.sg-dlg 为 position:static，offsetParent 是
   .sg-modal（position:fixed，覆盖整个视口 1600×900）；追加层给 ::before
   材质层与 ::after 边缘光学写的 position:absolute;inset:0 因此相对整个
   视口定位，而不是相对弹窗。把两个伪元素临时换成半透明色可视化后确认：
   红/绿两层都铺满 1770×905 的视口，弹窗内一个像素都没有。
   .sg-guide / .sg-card / .sg-fold / .sg-ball-knob 同样为 static，存在同一问题；
   .sg-top（sticky）、.sg-ball-panel / .sg-ball-bubble（absolute）本就
   positioned，不受影响。

   权威口径：
   · CSS Positioned Layout / MDN：absolute 定位元素的包含块是「最近的
     positioned 祖先」；isolation:isolate 只创建 stacking context，
     **不创建** absolute 后代的包含块 —— 上一版误以为 isolation 足够。
   · SwiftUI Material 文档：「If you need a material to have a particular
     shape, you can use the background(_:in:fillStyle:) modifier」，
     材质必须服从控件自身的形状与圆角，而不是铺满外层容器。
   · design guide「Rim light 1px edge」「Corner radius: 28 for cards」：
     边缘光与圆角属于控件自身轮廓；伪元素 inset:0 必须让宿主成为包含块。
   · 社区毛玻璃实现惯例：伪元素铺宿主时宿主须 position:relative，
     否则 inset:0 会挂到外层定位祖先上。

   修法：只给这 5 个 static 控件补 position:relative（不设 z-index、
   不改 top/left/宽高/圆角/背景），伪元素 inset:0 与 border-radius:inherit
   随即严格贴合各自框缘。业务层、材质层参数、边缘光学参数一律不动。
   =========================================================================== */
:root:root[data-material="rimlit"] .sg-guide,
:root:root[data-material="rimlit"] .sg-card,
:root:root[data-material="rimlit"] .sg-fold,
:root:root[data-material="rimlit"] .sg-dlg,
:root:root[data-material="rimlit"] .sg-ball-knob{position:relative}
`;

  const P = Object.freeze({
    refract: 80, bezel: 15, thick: 58, ior: 1.52,
    disp: 0.025, frost: 0.4, sat: 1.05, light: 88, refl: 0.40
  });
  const sd = (x, y, W, H, r) => {
    const qx = Math.abs(x - W / 2) - (W / 2 - r), qy = Math.abs(y - H / 2) - (H / 2 - r);
    return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
  };
  const clamp = (v, a, b) => v < a ? a : v > b ? b : v;
  const CHAIN = `
    <feFlood flood-color="rgb(128,128,128)" result="neutral"/>
    <feImage class="lg-map" href="" x="0" y="0" preserveAspectRatio="none" result="lensShape"/>
    <feComposite in="lensShape" in2="neutral" operator="over" result="mapRaw"/>
    <feComponentTransfer in="mapRaw" result="map">
      <feFuncA type="linear" slope="0" intercept="1"/>
    </feComponentTransfer>
    <feDisplacementMap class="d dG" in="SourceGraphic" in2="map" scale="54" xChannelSelector="R" yChannelSelector="G" result="warped"/>
    <feGaussianBlur class="soft" in="warped" stdDeviation="0" result="frost"/>
    <feColorMatrix class="sat" in="frost" type="saturate" values="1.05"/>`;

  let active = false, seq = 0, chainIdx = 0, ticket = 0, raf = 0;
  let svg = null, defs = null, styleEl = null;
  let obsApp = null, obsTheme = null;
  const cache = new Map(), GEO = new Map();
  const mk = () => { const c = document.createElement('canvas'); return [c, c.getContext('2d', { willReadFrequently: true })]; };
  const [mapC, mapX] = mk(), [specC, specX] = mk(), [tintC, tintX] = mk();

  function makeFilter() {
    const f = document.createElementNS(NS, 'filter');
    f.setAttribute('id', `lg-warp-c${chainIdx}`);
    f.setAttribute('filterUnits', 'userSpaceOnUse');
    f.setAttribute('primitiveUnits', 'userSpaceOnUse');
    f.setAttribute('x', '0'); f.setAttribute('y', '0');
    f.setAttribute('width', '100'); f.setAttribute('height', '100');
    f.setAttribute('color-interpolation-filters', 'sRGB');
    f.innerHTML = CHAIN;
    defs.appendChild(f);
    return f;
  }
  function geometry(W, H, rad) {
    const k = W + '/' + H + '/' + rad.toFixed(1);
    const hit = GEO.get(k); if (hit) return hit;
    const n = W * H, e = 1.5;
    const depth = new Float32Array(n), nx = new Float32Array(n), ny = new Float32Array(n), env = new Float32Array(n);
    for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
      const j = y * W + x;
      depth[j] = -sd(x, y, W, H, rad);
      let a = sd(x + e, y, W, H, rad) - sd(x - e, y, W, H, rad),
          b = sd(x, y + e, W, H, rad) - sd(x, y - e, W, H, rad);
      const l = Math.hypot(a, b) || 1; a /= l; b /= l;
      nx[j] = a; ny[j] = b;
      env[j] = 0.5 + 0.5 * Math.sin(Math.atan2(b, a) * 2 + 0.7);
    }
    const g = { W, H, rad, depth, nx, ny, env };
    GEO.set(k, g);
    if (GEO.size > 32) GEO.delete(GEO.keys().next().value);
    return g;
  }
  function rebind() {
    const n = ++seq;
    cache.forEach(c => {
      c.warp.id = `lg-warp-c${c.i}-${n}`;
      c.els.forEach(g => g.style.setProperty('--warp-url', `url(#${c.warp.id})`));
    });
    document.documentElement.style.setProperty('--sg-bezel', P.bezel + 'px');
  }
  const texSig = (fbz, isFloat) => [fbz.toFixed(1), P.thick, P.ior, P.refl, P.light, isFloat ? 1 : 0].join('/');
  // 每帧最多生成 6 张新折射纹理：视图/窗口缩放会让大量控件尺寸同时变化，
  // 旧实现在一个同步 build() 里对每组做 canvas 逐像素 + toDataURL，形成长任务卡死 UI。
  // 分帧后每帧都有进展，剩余组由 rAF 续做（MDN：避免长任务 / 让出主线程）。
  const MAX_NEW_TEX_PER_FRAME = 6;
  function build() {
    if (!active) return;
    const lr = P.light * Math.PI / 180, lx = Math.cos(lr), ly = Math.sin(lr);
    const groups = new Map();
    document.querySelectorAll(SEL).forEach(g => {
      // 隐藏容器（布局中不可见的区域）不参与纹理计算
      if (!g.getClientRects().length) return;
      const r = g.getBoundingClientRect();
      const W = Math.max(2, Math.round(r.width)), H = Math.max(2, Math.round(r.height));
      if (W < 8 || H < 8) return;
      const cssR = parseFloat(getComputedStyle(g).borderTopLeftRadius) || 16;
      const rad = Math.min(cssR, Math.min(W, H) / 2 - 2);
      const fbz = Math.min(P.bezel, Math.max(6, Math.min(W, H) / 3.2));
      const isFloat = g.classList.contains('sg-ball-knob');
      const S = isFloat ? Math.min(Math.min(W, H) * 0.9, fbz * 4.2)
                        : Math.min(P.refract, Math.min(W, H) * 0.9, fbz * 3.6);
      const sig = texSig(fbz, isFloat);
      const key = [W, H, rad.toFixed(1), sig].join('/');
      if (!groups.has(key)) groups.set(key, { key, W, H, rad, fbz, S, isFloat, sig, els: [] });
      groups.get(key).els.push(g);
    });
    const keep = new Set(), fresh = [];
    let made = 0, deferred = false;
    groups.forEach(gr => {
      keep.add(gr.key);
      const { W, H, rad, fbz, S, isFloat, sig, els } = gr;
      let c = cache.get(gr.key);
      if (!c) { c = { i: chainIdx++, warp: makeFilter(), els: [], sig: '' }; cache.set(gr.key, c); }
      c.els = els;
      if (c.sig !== sig) {
        if (made >= MAX_NEW_TEX_PER_FRAME) { deferred = true; return; }
        made += 1;
        const scale = Math.min(1, 240 / W, 240 / H);
        const sw = Math.max(8, Math.round(W * scale)), sh = Math.max(8, Math.round(H * scale));
        const fb = fbz * scale;
        const G = geometry(sw, sh, rad * scale);
        [mapC, specC, tintC].forEach(cv => { cv.width = sw; cv.height = sh; });
        const md = mapX.createImageData(sw, sh), sd_ = specX.createImageData(sw, sh), td = tintX.createImageData(sw, sh);
        const A = md.data, B = sd_.data, C = td.data;
        const guard = Math.max(1.0, fb * 0.06);
        for (let j = 0, n = sw * sh; j < n; j++) {
          const i = j * 4, dep = G.depth[j], t = clamp(dep / fb, 0, 1);
          if (dep < 0 || dep >= fbz - guard) { A[i] = 128; A[i + 1] = 128; A[i + 2] = 128; A[i + 3] = 255; }
          else {
            const cap = isFloat ? 0.40 : 0.34;
            const mag = cap * Math.pow(1 - t, 1.8);
            A[i] = 128 - 127 * G.nx[j] * mag; A[i + 1] = 128 - 127 * G.ny[j] * mag;
            A[i + 2] = 128; A[i + 3] = 255;
          }
          const band = dep >= fb - guard ? 0 : Math.exp(-dep / (0.55 * fb)) * (1 - t * t);
          const facing = Math.max(0, G.nx[j] * lx + G.ny[j] * ly), lit = 0.35 + 0.65 * Math.pow(facing, 1.6);
          const a = clamp(band * lit * P.refl, 0, 1), env = G.env[j];
          B[i] = 118 + 34 * facing - 12 * (1 - env);
          B[i + 1] = 146 + 34 * facing + 8 * env;
          B[i + 2] = 178 + 30 * facing + 12 * (1 - env);
          B[i + 3] = a * 255;
          const sm = t * t * (3 - 2 * t);
          C[i] = 255; C[i + 1] = 255; C[i + 2] = 255; C[i + 3] = (1 - sm) * 255;
        }
        mapX.putImageData(md, 0, 0); specX.putImageData(sd_, 0, 0); tintX.putImageData(td, 0, 0);
        c.mapURI = mapC.toDataURL('image/png');
        c.specURI = specC.toDataURL('image/png');
        c.maskURI = tintC.toDataURL('image/png');
        c.sig = sig;
        const im = c.warp.querySelector('.lg-map');
        im.setAttribute('href', c.mapURI); im.setAttribute('width', W); im.setAttribute('height', H);
        els.forEach(g => {
          g.style.setProperty('--spec', `url(${c.specURI})`);
          g.style.setProperty('--edge-mask', `url(${c.maskURI})`);
        });
        fresh.push(c.mapURI);
      }
      const f = c.warp;
      f.setAttribute('x', -W * 0.1); f.setAttribute('y', -H * 0.1);
      f.setAttribute('width', W * 1.2); f.setAttribute('height', H * 1.2);
      f.querySelector('.dG').setAttribute('scale', S);
      f.querySelector('.soft').setAttribute('stdDeviation', P.frost);
      f.querySelector('.sat').setAttribute('values', P.sat);
    });
    // 暂时隐藏的组件保留已生成纹理，重开弹窗/折叠不再重算；超过 48 组才淘汰当前不可见的旧纹理。
    if (cache.size > 48) {
      for (const k of cache.keys()) {
        if (cache.size <= 48) break;
        if (keep.has(k)) continue;
        const c = cache.get(k); c.warp.remove(); cache.delete(k);
      }
    }
    if (deferred) schedule(); // 下一帧续做剩余组，保证不出现无限循环也不留未完成组
    if (!fresh.length) return;
    const my = ++ticket;
    Promise.all(fresh.map(u => { const im = new Image(); im.src = u; return im.decode().catch(() => {}); }))
      .then(() => { if (my === ticket && active) rebind(); });
  }
  const schedule = () => {
    if (!active || raf) return;
    raf = requestAnimationFrame(() => { raf = 0; build(); });
  };

  function startMaterial() {
    if (active) return;
    active = true;
    svg = document.createElementNS(NS, 'svg');
    svg.setAttribute('id', 'lg-defs-host');
    svg.setAttribute('width', '0'); svg.setAttribute('height', '0');
    svg.setAttribute('aria-hidden', 'true');
    svg.setAttribute('style', 'position:absolute;width:0;height:0;overflow:hidden;pointer-events:none');
    defs = document.createElementNS(NS, 'defs');
    defs.id = 'lg-defs';
    svg.appendChild(defs);
    document.body.appendChild(svg);
    styleEl = document.createElement('style');
    styleEl.id = STYLE_ID;
    styleEl.textContent = MATERIAL_CSS;
    document.head.appendChild(styleEl);
    const root = document.documentElement;
    root.setAttribute('data-material', 'liquid');
    const statusOnly = m => {
      if (m.attributeName !== 'class') return false;
      const before = (m.oldValue || '').split(/\s+/).filter(x => x && x !== 'show-msg');
      const after = [...m.target.classList].filter(x => x !== 'show-msg');
      return before.length === after.length && before.every((v, i) => v === after[i]);
    };
    const app = document.getElementById('app');
    if (app) {
      obsApp = new MutationObserver(muts => {
        if (muts.length && muts.every(statusOnly)) return;
        schedule();
      });
      obsApp.observe(app, { subtree: true, attributes: true, attributeFilter: ['hidden', 'class'], attributeOldValue: true });
    }
    obsTheme = new MutationObserver(schedule);
    obsTheme.observe(root, { attributes: true, attributeFilter: ['data-theme'] });
    window.addEventListener('resize', schedule);
    setTimeout(schedule, 30);
  }

  function stopMaterial() {
    if (!active) return;
    active = false;
    if (raf) { cancelAnimationFrame(raf); raf = 0; }
    if (obsApp) { obsApp.disconnect(); obsApp = null; }
    if (obsTheme) { obsTheme.disconnect(); obsTheme = null; }
    window.removeEventListener('resize', schedule);
    const root = document.documentElement;
    root.removeAttribute('data-material');
    root.classList.remove('boost-refract', 'safe-mode');
    root.removeAttribute('data-force-material');
    root.removeAttribute('data-sg-ball-moving');
    root.style.removeProperty('--sg-bezel');
    if (styleEl) { styleEl.remove(); styleEl = null; }
    if (svg) { svg.remove(); svg = null; }
    defs = null;
    document.querySelectorAll(SEL).forEach(g => {
      g.style.removeProperty('--warp-url');
      g.style.removeProperty('--spec');
      g.style.removeProperty('--edge-mask');
    });
    cache.clear();
    GEO.clear();
    seq++; ticket++;
  }

  /* ---------- 云母 MICA：活动感/能力标注/可逆注入 ---------- */
  let micaOn = false, micaStyleEl = null, micaCleanup = [];
  function startMica() {
    if (micaOn) return;
    micaOn = true;
    const root = document.documentElement;
    micaStyleEl = document.createElement('style');
    micaStyleEl.id = 'sg-mica-material-style';
    micaStyleEl.textContent = MICA_CSS;
    document.head.appendChild(micaStyleEl);
    root.setAttribute('data-material', 'mica');
    const active = () => root.removeAttribute('data-window-inactive');
    const inactive = () => root.setAttribute('data-window-inactive', '');
    const onVisibility = () => { if (document.hidden) inactive(); else active(); };
    window.addEventListener('focus', active);
    window.addEventListener('blur', inactive);
    document.addEventListener('visibilitychange', onVisibility);
    micaCleanup.push(
      () => window.removeEventListener('focus', active),
      () => window.removeEventListener('blur', inactive),
      () => document.removeEventListener('visibilitychange', onVisibility)
    );
    const supportsBackdrop = !!(window.CSS && CSS.supports &&
      (CSS.supports('backdrop-filter', 'blur(2px)') || CSS.supports('-webkit-backdrop-filter', 'blur(2px)')));
    let reduced = null, contrast = null;
    try {
      if (window.matchMedia) {
        reduced = matchMedia('(prefers-reduced-transparency: reduce)');
        contrast = matchMedia('(forced-colors: active)');
      }
    } catch (e) {}
    const mark = () => root.setAttribute('data-fluent-capability',
      (!supportsBackdrop || (reduced && reduced.matches) || (contrast && contrast.matches)) ? 'solid-fallback' : 'compositor');
    mark();
    if (reduced && reduced.addEventListener) {
      reduced.addEventListener('change', mark);
      micaCleanup.push(() => reduced.removeEventListener('change', mark));
    }
    if (contrast && contrast.addEventListener) {
      contrast.addEventListener('change', mark);
      micaCleanup.push(() => contrast.removeEventListener('change', mark));
    }
    onVisibility();
  }
  function stopMica() {
    if (!micaOn) return;
    micaOn = false;
    micaCleanup.forEach(fn => { try { fn(); } catch (e) {} });
    micaCleanup = [];
    const root = document.documentElement;
    root.removeAttribute('data-window-inactive');
    root.removeAttribute('data-fluent-capability');
    if (micaStyleEl) { micaStyleEl.remove(); micaStyleEl = null; }
    if (root.getAttribute('data-material') === 'mica') root.removeAttribute('data-material');
  }
  /* ---------- 棱光 · Rimlit Material：独立注入、可逆、不预设壁纸 ---------- */
  let rimlitOn = false, rimlitStyleEl = null;
  function startRimlit() {
    if (rimlitOn) return;
    rimlitOn = true;
    rimlitStyleEl = document.createElement('style');
    rimlitStyleEl.id = RIMLIT_STYLE_ID;
    rimlitStyleEl.textContent = RIMLIT_CSS;
    document.head.appendChild(rimlitStyleEl);
    document.documentElement.setAttribute('data-material', 'rimlit');
  }
  function stopRimlit() {
    if (!rimlitOn) return;
    rimlitOn = false;
    const root = document.documentElement;
    if (root.getAttribute('data-material') === 'rimlit') root.removeAttribute('data-material');
    if (rimlitStyleEl) { rimlitStyleEl.remove(); rimlitStyleEl = null; }
  }
  function applyMaterial(val) {
    if (val === 'liquid') { stopMica(); stopRimlit(); if (!active) startMaterial(); }
    else if (val === 'mica') { stopMaterial(); stopRimlit(); startMica(); }
    else if (val === 'rimlit') { stopMaterial(); stopMica(); startRimlit(); }
    else { stopMica(); stopRimlit(); stopMaterial(); }
  }

  /* ---------- 背景壁纸（四种材质下都生效；按导入顺序生成壁纸1/2/…按钮） ---------- */
  let wpItems = [];
  let currentWallpaper = 'none';
  function wpStyle() {
    let el = document.getElementById(WP_STYLE_ID);
    if (!el) {
      el = document.createElement('style');
      el.id = WP_STYLE_ID;
      el.textContent = WP_CSS;
      document.head.appendChild(el);
    }
    return el;
  }
  function wpPersist() {
    try { localStorage.setItem(WALLPAPER_KEY, JSON.stringify({ active: currentWallpaper, items: wpItems })); return true; }
    catch (e) { return false; }
  }
  function syncWallpaperButtons() {
    const bar = document.getElementById('wallpaperToggle');
    if (bar) {
      bar.querySelectorAll('button[data-wallpaper-val^="custom:"]').forEach(b => b.remove());
      wpItems.forEach((_, i) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.dataset.wallpaperVal = 'custom:' + i;
        b.textContent = '壁纸' + (i + 1);
        bar.appendChild(b);
      });
      bar.querySelectorAll('button[data-wallpaper-val]').forEach(b => {
        b.classList.toggle('on', b.dataset.wallpaperVal === currentWallpaper);
      });
    }
    const note = document.getElementById('wallpaperState');
    if (note) {
      if (currentWallpaper.startsWith('custom:')) note.textContent = '自定义壁纸已启用（透明度 70%），四种界面材质下都显示。';
      else note.textContent = wpItems.length ? '选择一张已导入壁纸，或继续导入新壁纸；四种界面材质下都显示。' : '默认无壁纸；导入后自动保存，四种界面材质下都显示。';
    }
  }
  function applyWallpaper(val, persist) {
    const prev = currentWallpaper;
    let idx = -1;
    if (val === 'none' || !val) currentWallpaper = 'none';
    else if (typeof val === 'string' && val.startsWith('custom:')) {
      idx = Number(val.slice(7));
      if (!Number.isInteger(idx) || idx < 0 || idx >= wpItems.length) return false;
      currentWallpaper = val;
    } else return false;
    if (currentWallpaper === 'none') {
      const el = document.getElementById(WP_STYLE_ID);
      if (el) el.remove();
      document.documentElement.style.removeProperty('--sg-wallpaper');
    } else {
      wpStyle();
      document.documentElement.style.setProperty('--sg-wallpaper', `url("${wpItems[idx]}")`);
    }
    document.documentElement.toggleAttribute('data-wallpaper-active', currentWallpaper !== 'none');
    if (persist && !wpPersist()) {
      currentWallpaper = prev;
      applyWallpaper(prev, false);
      setStatus('壁纸保存失败：本地空间不足，已保留原背景');
      return false;
    }
    syncWallpaperButtons();
    schedule();
    return true;
  }

  function bindControls() {
    const mBar = document.getElementById('materialToggle');
    if (mBar) mBar.addEventListener('click', e => {
      const b = e.target.closest('button[data-material-val]');
      if (!b) return;
      const val = b.dataset.materialVal;
      if (val !== 'matte' && val !== 'liquid' && val !== 'mica' && val !== 'rimlit') return;
      applyMaterial(val);
      mBar.querySelectorAll('button[data-material-val]').forEach(x => x.classList.toggle('on', x === b));
      try { localStorage.setItem(MATERIAL_KEY, val); } catch (e) { setStatus('界面材质保存失败，本次仍已生效'); }
    });
    const wBar = document.getElementById('wallpaperToggle');
    if (wBar) wBar.addEventListener('click', e => {
      const b = e.target.closest('button[data-wallpaper-val]');
      if (!b) return;
      applyWallpaper(b.dataset.wallpaperVal, true);
    });
    const fileInput = document.getElementById('wallpaperFile');
    const btnImport = document.getElementById('btnImportWallpaper');
    if (btnImport && fileInput) btnImport.addEventListener('click', () => fileInput.click());
    if (fileInput) fileInput.addEventListener('change', () => {
      const f = fileInput.files && fileInput.files[0];
      fileInput.value = '';
      if (!f) return;
      if (!f.type.startsWith('image/') || f.type === 'image/svg+xml') {
        setStatus('只支持 PNG / JPG / WebP 图片，已保留原背景');
        return;
      }
      const reader = new FileReader();
      reader.onerror = () => setStatus('壁纸读取失败，已保留原背景');
      reader.onload = () => {
        const src = String(reader.result || '');
        const im = new Image();
        im.onerror = () => setStatus('壁纸解析失败，已保留原背景');
        im.onload = () => {
          let data = src;
          const MAX = 1920;
          if (im.naturalWidth > MAX || im.naturalHeight > MAX) {
            const scale = Math.min(MAX / im.naturalWidth, MAX / im.naturalHeight);
            const c = document.createElement('canvas');
            c.width = Math.round(im.naturalWidth * scale);
            c.height = Math.round(im.naturalHeight * scale);
            c.getContext('2d').drawImage(im, 0, 0, c.width, c.height);
            data = c.toDataURL('image/jpeg', 0.85);
          }
          const idx = wpItems.push(data) - 1;
          if (!applyWallpaper('custom:' + idx, true)) {
            wpItems.pop();
            syncWallpaperButtons();
          } else setStatus('壁纸' + (idx + 1) + '已导入并保存');
        };
        im.src = src;
      };
      reader.readAsDataURL(f);
    });
    const btnClear = document.getElementById('btnClearWallpaper');
    if (btnClear) btnClear.addEventListener('click', () => {
      if (!currentWallpaper.startsWith('custom:')) { setStatus('当前未使用自定义壁纸'); return; }
      const idx = Number(currentWallpaper.slice(7));
      const removed = wpItems.splice(idx, 1)[0];
      const next = wpItems.length ? 'custom:' + Math.min(idx, wpItems.length - 1) : 'none';
      if (applyWallpaper(next, true)) setStatus('已清除壁纸' + (idx + 1));
      else {
        wpItems.splice(idx, 0, removed);
        applyWallpaper(currentWallpaper, false);
        setStatus('壁纸保存失败：本地空间不足，已保留原背景');
      }
    });
  }

  /* 细滚动条交互：默认 5px；点中或拖动滑条时恢复原 10px。
     Chromium 的 ::-webkit-scrollbar 宽度不受 :hover/:active 影响，
     故用 Pointer Events 给 <html> 挂 sg-scroll-active，CSS 侧按类切换宽度。 */
  function initScrollbarInteraction() {
    const root = document.documentElement;
    const activate = () => root.classList.add('sg-scroll-active');
    const deactivate = () => root.classList.remove('sg-scroll-active');
    const EDGE = 16; // 覆盖 10px 原宽滑条 + 命中误差
    document.addEventListener('pointerdown', e => {
      if (e.button !== 0) return;
      let box = e.target instanceof Element ? e.target : null;
      while (box && box !== root) {
        const cs = getComputedStyle(box);
        const r = box.getBoundingClientRect();
        if ((cs.overflowY === 'auto' || cs.overflowY === 'scroll') && box.scrollHeight > box.clientHeight + 2
            && e.clientX >= r.right - EDGE && e.clientX <= r.right + 2) { activate(); return; }
        if ((cs.overflowX === 'auto' || cs.overflowX === 'scroll') && box.scrollWidth > box.clientWidth + 2
            && e.clientY >= r.bottom - EDGE && e.clientY <= r.bottom + 2) { activate(); return; }
        box = box.parentElement;
      }
    }, true);
    ['pointerup', 'pointercancel', 'blur'].forEach(ev => window.addEventListener(ev, deactivate, true));
  }

  document.addEventListener('DOMContentLoaded', () => {
    bindControls();
    initScrollbarInteraction();
    let savedWp = 'none', savedMat = 'matte';
    try { savedWp = localStorage.getItem(WALLPAPER_KEY) || 'none'; } catch (e) {}
    try { savedMat = localStorage.getItem(MATERIAL_KEY) || 'matte'; } catch (e) {}
    let parsed = null;
    try { parsed = JSON.parse(savedWp); } catch (e) {}
    if (parsed && Array.isArray(parsed.items)) {
      wpItems = parsed.items.filter(x => typeof x === 'string' && x.startsWith('data:image/'));
      savedWp = wpItems.length && typeof parsed.active === 'string' ? parsed.active : 'none';
    } else if (typeof savedWp === 'string' && savedWp.startsWith('custom:')) {
      const data = savedWp.slice(7);
      wpItems = data.startsWith('data:image/') ? [data] : [];
      savedWp = wpItems.length ? 'custom:0' : 'none';
    }
    if (!applyWallpaper(savedWp, false)) applyWallpaper('none', false);
    if (savedMat !== 'matte' && savedMat !== 'liquid' && savedMat !== 'mica' && savedMat !== 'rimlit') savedMat = 'matte';
    applyMaterial(savedMat);
    const mBar = document.getElementById('materialToggle');
    if (mBar) mBar.querySelectorAll('button[data-material-val]').forEach(x => x.classList.toggle('on', x.dataset.materialVal === savedMat));
  });
})();