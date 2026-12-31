// 可视化/详情页/歌词窗口行为级验证器：jsdom 真实执行 src/player.js 的链路。
// 由 tests/test_visual_behavior.py 调用；SG_PLAYER_JS 可指向变异副本做敏感性回归。
const { JSDOM } = require('jsdom');
const fs = require('fs');
const path = require('path');

const app = path.resolve(__dirname, '..');
const html = fs.readFileSync(process.env.SG_HTML || path.join(app, 'src/index.html'), 'utf8');
const src = fs.readFileSync(process.env.SG_PLAYER_JS || path.join(app, 'src/player.js'), 'utf8');

let calls = [];
let listeners = {};

function makeDom(injectMark, own) {
  const dom = new JSDOM(html, { runScripts: 'outside-only', url: 'http://localhost/' });
  const w = dom.window;
  if (injectMark) w.__SG_DESKTOP_LYRIC__ = true;
  const box = { calls: [], listeners: {} };
  const cc = own ? box.calls : calls;
  const ll = own ? box.listeners : listeners;
  w.__box__ = box;
  w.__TAURI__ = {
    core: {
      invoke: async (c, a) => {
        cc.push({ command: c, args: a });
        if (c === 'mini_window_state') return { active: false, width: 1280, height: 800, x: 10, y: 20 };
        if (c === 'desktop_lyric_state') return false;
        if (c === 'stream_proxy') return { ok: true, base: 'http://127.0.0.1:9', token: 'tk', port: 9 };
        return { ok: true, status: 'ok', command: c, message: '' };
      },
      convertFileSrc: p => 'asset://' + p
    },
    event: { listen: async (n, h) => { ll[n] = h; return () => {}; }, emit: async () => {} },
    dialog: { open: async () => null }
  };
  return { dom, w, cc, ll };
}

const { w } = makeDom(false);
const cut = src
  .replace(/\/\/ 启动分流：[\s\S]*$/, '')
  .replace(/if \(document\.readyState === 'loading'\)[\s\S]*?else initPlayer\(\);/, '');

const harness = `
(async () => {
  const R = {}; const errs = [];
  try {
    byId('playerView').hidden = false;
    initPlayer();
    R.init = true;

    // V1 详情页开合：控制台归位、模态声明撤销、焦点不锁死
    // （页面内精简布局已整体移除，不再有紧凑态互斥路径）
    openDetailPage();
    R.v1_opened = state.detailOpen;
    R.v1_dock_in_detail = byId('plDetailPage').contains(byId('plDock'));
    R.v1_modal = byId('plDetailPage').getAttribute('aria-modal');
    closeDetailPage();
    R.v1_closed = state.detailOpen;
    R.v1_dock_home = byId('playerView').contains(byId('plDock'));
    // 强判定：关闭后 dock 必须脱离详情页（contains 对 playerView 是弱判定，详情页本就是其子节点）
    R.v1_dock_in_detail_after = byId('plDetailPage').contains(byId('plDock'));
    R.v1_dock_hidden = byId('plDock').hidden;
    R.v1_modal_after = byId('plDetailPage').getAttribute('aria-modal');
    R.v1_body_active = document.body.classList.contains('pl-detail-active');
    R.v1_no_compact_entry = (typeof toggleCompactView === 'undefined' && !byId('plBtnMini'));
    let stopped = false;
    const ev = new window.KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    document.addEventListener('keydown', e => { if (e.defaultPrevented) stopped = true; }, true);
    trapDetailFocus(ev);
    R.v1_trap_stopped = stopped;

    // 无紧凑态后详情页可重复开合，state 也不再有 compact 字段
    openDetailPage(); closeDetailPage(); openDetailPage();
    R.v1_reopen = state.detailOpen;
    R.v1_no_compact_state = !('compact' in state);
    closeDetailPage();

    // V2 可视化歌词：高亮增量更新、track 位移、不重建 DOM
    const box = byId('sgVizLyrics'), track = byId('sgVizTrack');
    const stubRect = (el, top, h) => { el.getBoundingClientRect = () => ({ top, height: h, bottom: top + h, left: 0, right: 0, width: 400, x: 0, y: top }); };
    const stubOffset = (el, top, h) => { Object.defineProperty(el, 'offsetTop', { configurable: true, get: () => top }); Object.defineProperty(el, 'offsetHeight', { configurable: true, get: () => h }); };
    stubRect(box, 0, 300);
    state.visualizer = true;
    state.lyricLines = Array.from({ length: 12 }, (_, i) => ({ t: i * 10, text: '歌词行' + i }));
    state.lyricIdx = 0; vizLyricSig = '';
    paintVisualizerLyrics();
    R.v2_lines = track.querySelectorAll('.sg-viz-line').length;
    const firstNode = track.firstChild;
    [...track.children].forEach((el, i) => { stubRect(el, i * 48, 40); stubOffset(el, i * 48, 40); });
    stubOffset(track, 0, 0); stubOffset(box, 0, 0);
    state.lyricIdx = 6; paintVisualizerLyrics();
    R.v2_same_node = (track.firstChild === firstNode);
    R.v2_on_index = [...track.children].findIndex(e => e.classList.contains('on'));
    R.v2_shift = box.style.getPropertyValue('--viz-shift');
    state.lyricIdx = 10; paintVisualizerLyrics();
    R.v2_shift2 = box.style.getPropertyValue('--viz-shift');
    R.v2_shift_moves = (R.v2_shift !== R.v2_shift2);
    state.lyricLines = [{ t: 0, text: '新歌第一行' }, { t: 10, text: '新歌第二行' }];
    state.lyricIdx = 0; paintVisualizerLyrics();
    R.v2_rebuild_on_new_song = (track.querySelectorAll('.sg-viz-line').length === 2 && track.firstChild !== firstNode);

    // V3 绝不使用 scrollIntoView（会滚动整条祖先链）
    let siv = 0;
    Element.prototype.scrollIntoView = function () { siv += 1; };
    state.lyricLines = Array.from({ length: 12 }, (_, i) => ({ t: i * 10, text: '歌词行' + i }));
    vizLyricSig = ''; paintVisualizerLyrics();
    [...track.children].forEach((el, i) => { stubRect(el, i * 48, 40); stubOffset(el, i * 48, 40); });
    stubOffset(track, 0, 0); stubOffset(box, 0, 0);
    state.lyricIdx = 5; updateLyricHighlight(55);
    R.v3_scrollIntoView_calls = siv;
  } catch (e) { errs.push(String(e && e.stack || e)); }
  console.log('RESULT:' + JSON.stringify({ R, errs, listeners: Object.keys(__TAURI__.event ? {} : {}) }));
})();
`;

// V4 单独 DOM：注入窗口标记 + 让 boot 真正执行，验证形态完整且不进 initPlayer
function runLyricWindowBoot() {
  const { w: lw } = makeDom(true, true);
  const box = lw.__box__;
  const R = {};
  try {
    // jsdom 的 runScripts:'outside-only' 不执行 HTML 内联 script；手动执行 head critical，
    // 等价于真机「首帧前同步打标记」，用于验证内联逻辑本身。
    const m = html.match(/<script>\s*\(function\(\)\{[\s\S]*?\}\)\(\);\s*<\/script>/);
    R.v4_inline_present = !!m;
    if (m) lw.eval(m[0].replace(/<\/?script>/g, ''));
    R.v4_head_class = lw.document.documentElement.classList.contains('is-lyric-window');
    R.v4_head_inline_style = !!lw.document.getElementById('sg-lyric-critical');
    // 剥离尾部两行启动语句（保留 boot 定义），由 harness 显式调用，规避 DOMContentLoaded 时序。
    const cutBoot = src.replace(/if \(document\.readyState === 'loading'\) document\.addEventListener\('DOMContentLoaded', boot, \{ once: true \}\);\s*else boot\(\);\s*$/, '');
    R.v4_boot_cut = (cutBoot !== src);
    lw.eval(cutBoot + '\n; boot();');
    R.v4_body_class = lw.document.body.classList.contains('is-lyric-window');
    R.v4_root_shown = !lw.document.getElementById('sgDesktopLyric').hidden;
    R.v4_lines = lw.document.querySelectorAll('#sgLyricLines .sg-lyric-line').length;
    // 不走 initPlayer：不应发出启动读回命令
    R.v4_initplayer_calls = box.calls.filter(c => ['mini_window_state', 'desktop_lyric_state'].includes(c.command)).length;
    R.v4_listeners = Object.keys(box.listeners);
    const before = box.calls.length;
    const evt = new lw.MouseEvent('pointerdown', { bubbles: true, cancelable: true, button: 0 });
    lw.document.getElementById('sgLyricLines').dispatchEvent(evt);
    return new Promise(res => setTimeout(() => {
      R.v4_drag_calls = box.calls.slice(before).filter(c => c.command === 'desktop_lyric_drag').length;
      const diag = lw.document.getElementById('sgLyricDiag');
      R.v4_diag_hidden = diag ? diag.hidden : null;
      res(R);
    }, 120));
  } catch (e) { R.v4_err = String(e); return Promise.resolve(R); }
}

runLyricWindowBoot().then(v4 => {
  const orig = console.log;
  let captured = null;
  console.log = x => { if (typeof x === 'string' && x.startsWith('RESULT:')) captured = x.slice(7); };
  try { w.eval(cut + '\n' + harness); } catch (e) { captured = JSON.stringify({ errs: ['eval: ' + e] }); }
  finally { console.log = orig; }
  let obj;
  try { obj = captured ? JSON.parse(captured) : { errs: ['harness 未产出 RESULT'] }; }
  catch (e) { obj = { errs: ['RESULT 解析失败 ' + e] }; }
  obj.R = obj.R || {};
  obj.R.v4 = v4;
  orig('RESULT:' + JSON.stringify(obj));
  // initPlayer 的 setInterval 会保活 Node；RESULT 已打印，显式退出。
  setTimeout(() => process.exit(0), 10);
});
