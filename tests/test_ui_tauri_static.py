# -*- coding: utf-8 -*-
"""Tauri 新前端静态等价断言：对照 ui_ng 的 62 条结构断言，检查前端三件套。

判过标准：全部 check 通过 → 退出码 0；任一失败 → 打印失败清单并退出码 1。
纯静态读文件，不 import 产品代码、不弹窗、不联网、不测试行为实现细节。

运行：python tests/test_ui_tauri_static.py
"""

import io
import json
import pathlib
import re
import sys

sys.stdout = io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8")

_HERE = pathlib.Path(__file__).resolve().parent
_APP = _HERE.parent
_HTML = _APP / "src" / "index.html"
_CSS = _APP / "src" / "style.css"
_JS = _APP / "src" / "main.js"
_ICON = _APP / "src" / "assets" / "ball_icon.png"

FAILS = []


def check(name, cond, detail=""):
    if cond:
        print("PASS  %s" % name)
    else:
        FAILS.append(name)
        print("FAIL  %s  %s" % (name, detail))


def css_block(css, selector):
    m = re.search(re.escape(selector) + r"\s*\{([^{}]*)\}", css)
    return m.group(1) if m else ""


def main():
    if not all(p.is_file() for p in (_HTML, _CSS, _JS)):
        check("源文件存在", False, "找不到 index.html / style.css / main.js")
        return 1

    h = _HTML.read_text(encoding="utf-8")
    c = _CSS.read_text(encoding="utf-8")
    j = _JS.read_text(encoding="utf-8")
    jc = j.replace(" ", "")

    # ---------- A 悬浮球基础 ----------
    check("A2 拖动三件套 pointerdown/move/up",
          all(k in j for k in ("pointerdown", "pointermove", "pointerup")))
    check("A3 setPointerCapture 防止拖出丢事件", "setPointerCapture" in j)
    check("A4 点击开合 toggle('open')", "toggle('open')" in j)
    check("A5 点外部收起（document 级 pointerdown + remove open）",
          "document.addEventListener" in j and "remove('open')" in j)
    check("A6 前端加载 JS 注入页面", "script type=\"module\"" in h and "main.js" in h)

    # ---------- B 定位 ----------
    ball = css_block(c, ".sg-ball")
    panel = css_block(c, ".sg-ball-panel")
    check("B1 锚点固定尺寸防挤压瞬移",
          bool(re.search(r"width:\s*\d+px", ball)) and bool(re.search(r"height:\s*\d+px", ball)))
    check("B2 展开面板后小球保留",
          "display:flex" in css_block(c, ".sg-ball.open .sg-ball-knob")
          and "display:none" not in css_block(c, ".sg-ball.open .sg-ball-knob"))
    check("B3 面板绝对定位", "position:absolute" in panel)
    check("B4 面板不用 order:-1 抢占小球位置",
          not re.search(r"(?<![-\w])order\s*:\s*-1", panel))
    check("B5 面板定位在小球上方",
          "bottom:calc(100%" in panel.replace(" ", ""))
    gear_ns = css_block(c, ".sg-gear").replace(" ", "")
    gear_hover = css_block(c, ".sg-gear:hover").replace(" ", "")
    check("B6 齿轮透明底+极淡边框、不叠 backdrop-filter",
          "background:transparent" in gear_ns
          and "backdrop-filter" not in gear_ns
          and "border:1pxsolidrgba(255,255,255,.22)" in gear_ns)
    check("B6b hover 时边框升到正常玻璃描边反馈",
          "border-color:var(--sg-glass-border)" in gear_hover)
    check("B7 齿轮与 logo 同尺寸 42px",
          all("42px" in css_block(c, s) for s in (".sg-gear", ".sg-logo")))

    # ---------- C 按钮在立绘上方 ----------
    i_lift, i_mascot = h.find("sg-lift"), h.find("sg-mascot")
    check("C1 面板内按钮块排在立绘之前", i_lift != -1 and i_mascot != -1 and i_lift < i_mascot)
    check("C2 开始下载按钮带 sg-ball-start 标记", "sg-ball-start" in h and "sg-ball-start" in j)
    check("C3 双击走 startDownload→btn.click()",
          "function startDownload" in j and "btn.click()" in j and "sg-ball-start" in j)
    check("C4 单击/双击靠计时器区分",
          "clickTimer" in j and "clearTimeout(clickTimer)" in j
          and "setTimeout" in j and "toggle('open')" in j)

    # ---------- O 界面按钮与状态提示调整 ----------
    check("O1 删除「复制输出路径」按钮", "复制输出路径" not in h)
    check("O2 歌单卡「打开保存目录」在「浏览」之前",
          "打开保存目录" in h and "浏览" in h and h.index("打开保存目录") < h.index("浏览"))
    check("O3 路径框设了缩窄上限", "max-width:calc(100% - 290px)" in h)
    settings_at = h.index('id="cardSettings"')
    result_at = h.index('id="cardResult"')
    settings_card = h[settings_at:result_at]
    result_head = h[result_at:h.index('class="sg-card-body sg-res-stat"', result_at)]
    check("O4 设置卡改名音源选择；重试失败项按钮已接线到设置卡，复制结果/复制失败清单/清空结果在匹配结果卡右上角",
          "<h2>音源选择</h2>" in settings_card
          and all(x not in settings_card for x in ("btnCopyResult", "btnRetry", "btnCopyFailed", "btnClearResult"))
          and 'id="btnRetry"' not in h and 'id="btnRetryFailed"' in h
          and "bindById('btnRetryFailed'" in j
          and all(x in result_head for x in ('id="btnCopyResult"', 'id="btnCopyFailed"', 'id="btnClearResult"'))
          and "打开输出目录" not in h)
    check("O5 结果卡右上角动作区横排可换行，三个工具按钮与原有结果按钮同组",
          "display:flex;flex-wrap:wrap;align-items:center;gap:9px" in css_block(c, ".sg-card-actions")
          and all(x in j for x in ("bindById('btnCopyResult'", "bindById('btnCopyFailed'", "bindById('btnClearResult'")))
    check("O6 主界面去掉独立状态栏",
          "sg-statusbar" not in h and "sg-status" not in c and "sg-dot" not in c)
    check("O7 状态写气泡并加 show-msg 定时撤销",
          "sg-ball-bubble-text" in j and "show-msg" in j
          and "setTimeout" in j and "remove('show-msg')" in j)
    check("O8 CSS 支持 show-msg 冒气泡",
          ".sg-ball.show-msg:not(.open) .sg-ball-bubble" in c
          and "text-overflow:ellipsis" in css_block(c, ".sg-ball-bubble"))
    check("N1 设置弹窗过渡压成 0",
          "transition-duration:0s!important" in c and "animation-duration:0s!important" in c)

    # ---------- D 汇总字样在结果卡内左下角 ----------
    i_box, i_sum = h.find("sg-reslist"), h.find("sg-summary-foot")
    check("D1 汇总字样在结果列表之后", i_box != -1 and i_sum != -1 and i_box < i_sum)
    check("D2 汇总字样类名 sg-summary-foot 存在", "sg-summary-foot" in h)
    check("D3 汇总字样左对齐", "text-align:left" in css_block(c, ".sg-summary-foot").replace(" ", ""))

    # ---------- E 集成钩子 ----------
    check("E1 下载中切 downloading class",
          "classList.add('downloading')" in j and "classList.remove('downloading')" in j)

    # ---------- F 悬浮球图标 ----------
    check("F1 悬浮球图标资产存在且非空", _ICON.is_file() and _ICON.stat().st_size > 0)
    check("F2 小球用 ball_icon.png 图标",
          "ball_icon.png" in css_block(c, ".sg-ball-knob::before") and "url(" in css_block(c, ".sg-ball-knob::before"))

    # ---------- G Cookie 开关 ----------
    check("G1 按是否有已保存 cookie 决定开关初始状态",
          "sg_cookie_saved" in j and "is-disabled" in j)
    # 旧断言查「上次保存/取消导入」文案，交付基线已改为磁盘现读与粘贴即导入（修整失效断言）。
    check("G6 B站初始文案标明正在读取磁盘 cookies.txt",
          "正在读取程序目录 cookies.txt" in h and "invoke('bili_cookie_state')" in j
          and "以磁盘文件为准" in j and "上次 WebView 缓存与磁盘不一致" in j)
    check("G7 统一入口粘贴内容只交后端导入，成功后清空输入框并刷新磁盘状态",
          "invoke('import_cookie_text'" in j and "invoke('import_netease_cookie_text'" in j
          and "srcPaste.value = ''" in j and "markBiliCookieImported(r.message)" in j
          and "refreshBiliCookieState()" in j and "btnImportSourceCookie" in h)

    # ---------- H 扫码登录二维码 ----------
    check("H1/H2 二维码以 data URI 显示，不把网页地址塞进 img",
          "data:image/png;base64" in j and "qr_start_multi" in j)

    # ---------- I 顶栏 ----------
    check("I1 顶栏没有 ▾ 收进托盘按钮", "▾" not in h and "tray_btn" not in h)
    check("I2 顶栏齿轮保留", "sg-gear" in h and "icon_gear_64.png" in h)

    # ---------- J 歌单输入框占位示例 ----------
    check("J1 占位示例三行、去掉星河万里",
          "晴天" in h and "反方向的钟+周杰伦" in h
          and "Shots Broiler Remix版" in h and "星河万里" not in h)

    # ---------- K 设置-匹配页 ----------
    check("K1 优先级词条补充说明新文案与仅对B站生效",
          "出场无预设" in h and "仅对 B站生效" in h
          and "词条越靠上，优先级越高" in h
          and "当视频标题出现这个词时，该视频会被优先选中" in h)
    check("K2 删除提示新文案", "请先选择要删除的词条" in j)
    check("K3 恢复默认与添加并列，上移下移独立一行",
          h.index("btnAddWord") < h.index("btnResetWords") < h.index("btnUpWord"))
    check("K4 默认词条无预设、空态提示与恢复默认一致",
          "renderWords([])" in j and "出场无预设" in j
          and "sg-word-empty" in j
          and "sg-word-empty" in (_APP / "src" / "icon-buttons.css").read_text(encoding="utf-8")
          and "['原唱', '官方', '现场', 'LIVE']" not in j)

    # ---------- L 使用说明内置弹窗 ----------
    check("L1 使用说明改为程序内弹窗读 md", "dlgManual" in h and "read_manual" in j)
    check("L2 带滚动样式", "sg-manual-md" in h and "overflow-y:auto" in c)
    check("L3 弹窗有关闭按钮", "btnCloseManual" in h)

    # ---------- P 悬浮球动态效果 ----------
    phys_keys = (
        "BALL_GRAVITY=0.0014", "BALL_RESTITUTION=0.78",
        "BALL_GROUND_FRICTION=0.0025", "BALL_REST_VY=0.04", "BALL_REST_VX=0.015",
        "BALL_MAX_STEP=50", "BALL_VELOCITY_WINDOW=150", "BALL_PEAK_WEIGHT=0.5",
        "BALL_ACCEL_REF=8000", "BALL_ACCEL_GAIN=0.6",
        "BALL_THROW_MIN=500", "BALL_MAX_SPEED=3600",
    )
    check("P1 复用 dsh-pet 物理常量 12 项", all(k in jc for k in phys_keys))
    check("P2 softClampSpeed 软上限不撞顶",
          "functionsoftClampSpeed" in jc
          and "BALL_MAX_SPEED*(1-Math.exp(-speed/BALL_MAX_SPEED))" in jc)
    check("P3 throwVelocity 用窗口采样+峰值+加速度增益",
          "functionthrowVelocity" in jc and "BALL_VELOCITY_WINDOW" in jc
          and "peakSpeed" in jc and "gain" in jc
          and "if(speed<BALL_THROW_MIN)return{vx:0,vy:0}" in jc)
    check("P4 ballStep 纯函数",
          "functionballStep(state,dt,view)" in jc
          and "vy=state.vy+BALL_GRAVITY*step" in jc
          and "vx=Math.abs(vx)*BALL_RESTITUTION" in jc
          and "vx*=Math.max(0,1-BALL_GROUND_FRICTION*step)" in jc
          and "atRest" in jc)
    check("P5 投掷后逐帧滑行+落地挤压+抓住",
          "functionglide(vx,vy)" in jc and "requestAnimationFrame(step)" in jc
          and "if(next.bounced)squash(1.1)" in jc and "stopGlide()" in jc
          and "if(vel.vx||vel.vy)glide(vel.vx,vel.vy)" in jc)
    check("P5b 飞行中被选中即停住且不误触",
          "functionstopGlide(){if(glideFrame){cancelAnimationFrame(glideFrame);glideFrame=0;returntrue;}returnfalse;}" in jc
          and "if(stopGlide())ballCaught=true" in jc
          and "elseif(ballCaught)" in jc
          and jc.count("ballCaught=false") >= 2)
    check("P6 单击开合/双击下载/点外部收起不回退",
          "clickTimer" in jc and "toggle('open')" in jc
          and "startDownload()" in jc and "btn.click()" in jc and "remove('open')" in jc)
    before_css = css_block(c, ".sg-ball-knob::before").replace(" ", "")
    check("P7 球内图片裁成圆形、球本体尺寸不变",
          "transform:scale(1)" in before_css
          and "width:56px;height:56px" in before_css
          and "width:60px;height:60px" in css_block(c, ".sg-ball-knob").replace(" ", "")
          and "transform:scale(1.05)" in css_block(c, ".sg-ball-knob:hover::before").replace(" ", ""))
    knob_css = css_block(c, ".sg-ball-knob").replace(" ", "")
    check("P7b 球壳留玻璃壳但去掉边线",
          "border:" not in knob_css
          and "box-shadow:04px14pxrgba(0,0,0,.28)" in knob_css
          and "linear-gradient(180deg,var(--sg-glass-1),var(--sg-glass-2))" in knob_css)
    check("P8 气泡弹出动画+减少动态偏好降级",
          "@keyframes sg-ball-pop" in c and "animation:sg-ball-pop" in c
          and "scale(.8)" in c.replace(" ", "") and "prefers-reduced-motion:reduce" in c)

    # ---------- Q 结果区状态字样 ----------
    check("Q1 状态字样靠右共用 sg-pill",
          "margin-left:auto" in css_block(c, ".sg-pill")
          and "sg-pill sg-pill-" in j)

    # ---------- R 云母 MICA 与材质性能（2026-12-24） ----------
    def js_template(name):
        m = re.search(r"const " + name + r" = `([\s\S]*?)`;", j)
        return m.group(1) if m else ""

    mica = js_template("MICA_CSS")
    liquid = js_template("MATERIAL_CSS")
    check("R1 界面材质新增云母MICA，保留磨砂与液态并校验存储值",
          'data-material-val="mica">云母MICA<' in h
          and "matte" in j and "liquid" in j and "'mica'" in j
          and "applyMaterial(" in j)
    check("R2 云母样式独立动态注入、退出成对移除并标记窗口失焦",
          "sg-mica-material-style" in j and mica
          and "data-material" in j and "removeAttribute('data-material')" in j
          and "function stopMica()" in j and "micaStyleEl.remove()" in j
          and "data-window-inactive" in j and "visibilitychange" in j)
    # 每个含组件选择器的规则头必须限定在云母材质作用域内（@media 内部规则同样受限）
    heads = []
    for m in re.finditer(r"([^{}]+)\{", re.sub(r"/\*[\s\S]*?\*/", "", mica)):
        head = m.group(1).strip()
        if head.startswith("@") or "%" in head or head in ("from", "to"):
            continue
        heads.append(head)
    check("R3 云母规则全部限定在 data-material=mica，不污染磨砂/液态",
          bool(heads) and all((":root:root[data-material=\"mica\"]" in x) for x in heads)
          and ":root:root[data-material=\"mica\"] .sg-shell" in mica)
    check("R4 Mica不透明基层、Acrylic仅用于浮层、Smoke用于模态且各自可辨",
          "background:var(--mica-base)" in mica
          and "--mica-base:#EEF3F9" in mica and "--mica-base:#2A3342" in mica
          and "backdrop-filter:blur(30px) saturate(1.35)" in mica
          and "backdrop-filter:blur(24px) saturate(1.3)" in mica
          and "--smoke:rgba(0,0,0,.42)" in mica and ".sg-modal{" in mica)
    check("R5 内容层去掉逐个背景模糊，保留主按钮/危险按钮/选中/锁定的语义色",
          ":root:root[data-material=\"mica\"] :is(.sg-top,.sg-card,.sg-btn,.sg-gear,.sg-ball-knob,.sg-ball-panel,.sg-fold,.sg-dlg,.sg-qopt,.sg-toggle button,.sg-tab)" in mica
          and "backdrop-filter:none" in mica
          and ":not(.sg-btn-primary)" in mica and ":not(.sg-btn-danger)" in mica
          and ":not(.on)" in mica and ":not(.is-locked)" in mica)
    check("R6 深色修复同时覆盖显式深色与系统深色，不用裸后代选择器",
          mica.count(':root:root[data-material="mica"][data-theme="dark"]') >= 6
          and mica.count(':root:root[data-material="mica"]:not([data-theme="light"])') >= 6
          and 'prefers-color-scheme:dark' in mica
          and "min-height:100%;display:flow-root" in mica.replace("\n", "").replace(" ", ""))
    check("R7 无障碍回退：降透明实色、高对比度系统色、前端能力探测",
          "prefers-reduced-transparency:reduce" in mica
          and "background:var(--mica-solid)!important" in mica
          and "@media(forced-colors:active)" in mica
          and "background:Canvas!important" in mica
          and "prefers-reduced-transparency: reduce" in j and "forced-colors: active" in j
          and "data-fluent-capability" in j and "solid-fallback" in j)
    check("R8 自定义壁纸在云母下可见：低透明 tint 叠壁纸、卡片与顶栏按明暗降遮盖、失焦保留底图",
          "data-wallpaper-active" in j
          and "--mica-wall-tint:rgba(238,243,249,.28)" in mica
          and "--mica-wall-tint:rgba(42,51,66,.34)" in mica
          and "--mica-wall-idle:rgba(243,243,243,.44)" in mica
          and mica.count("--mica-wall-idle:rgba(36,36,36,.48)") == 2
          and "[data-window-inactive][data-wallpaper-active] .sg-shell" in mica
          and "var(--sg-wallpaper) center/cover no-repeat" in mica
          and "--mica-content:rgba(255,255,255,.56)" in mica
          and "--mica-content:rgba(24,32,46,.58)" in mica
          and "--mica-base-alt:rgba(220,232,245,.76)" in mica
          and "--mica-base-alt:rgba(42,56,78,.80)" in mica)
    check("R9 悬浮球拖动按帧合并：指针只记位置，rAF 单次写 transform 合成层",
          "dragPending" in j and "requestAnimationFrame(flushDrag)" in j
          and "ball.style.transform = 'translate3d(" in j
          and "ball.style.willChange = on ? 'transform' : ''" in j
          and "document.documentElement.setAttribute('data-sg-ball-moving', '')" in j
          and "if (dragFrame) { cancelAnimationFrame(dragFrame); dragFrame = 0; }" in j
          and "setMotion(true)" in j and "setMotion(false)" in j
          and "dragPending = { left: nx, top: ny };" in j)
    check("R10 运动帧暂停逐帧 SVG 位移滤镜与全局高成本背景滤镜，静止立即恢复折射",
          'html[data-material="liquid"][data-sg-ball-moving] :is(' in liquid
          and "backdrop-filter:blur(8px) saturate(1.08)" in liquid
          and "backdrop-filter:blur(10px) saturate(1.12)" in liquid
          and "transition:none" in liquid
          and "data-material=\"liquid\"][data-sg-ball-moving] .sg-ball-knob:hover::before{transform:none}" in liquid
          and "root.removeAttribute('data-sg-ball-moving')" in j
          and "root.removeAttribute('data-force-material')" in j)
    check("R11 液态纹理生成按帧合并并复用，隐藏组件保留纹理、缓存上限 48，退出取消挂起帧",
          "raf = requestAnimationFrame(() => { raf = 0; build(); });" in j and "cancelAnimationFrame(raf)" in j
          and "if (!fresh.length) return;" in j
          and "if (cache.size > 48)" in j and "if (keep.has(k)) continue;" in j
          and "Promise.all(fresh.map(" in j)
    mica_shell = mica[mica.index(':root:root[data-material="mica"] .sg-shell{'):]
    mica_shell = mica_shell[:mica_shell.index("}")]
    check("R12 云母主壳与磨砂/液态同宽对齐：不再左右缩进、圆角或投影露边，壁纸只作为整幅底层",
          "position:relative;" in mica_shell and "padding-bottom:20px;" in mica_shell
          and "background:var(--mica-base)" in mica_shell
          and "margin:" not in mica_shell and "width:" not in mica_shell
          and "border-radius" not in mica_shell and "box-shadow" not in mica_shell
          and mica.count("var(--sg-wallpaper) center/cover no-repeat") == 2)
    check("R13 Cookie 未导入或校验失效时开关禁用；以磁盘登录校验解锁，导入成功后再校验",
          "sw.checked = false;" in j and "sw.disabled = true;" in j
          and "if (sw.disabled) return;" in j
          and "const valid = has && probed && isLogin;" in j
          and "sw.checked = valid; sw.disabled = !valid;" in j
          and "markBiliCookieImported(r.message)" in j)
    check("R14 桌面右键：结果卡空白处仍是四个结果操作；候选区交给应用菜单；屏蔽 WebView 原生菜单",
          "resBox.addEventListener('contextmenu'" not in j
          and "if (e.target.closest('.sg-cand')) return;" not in j
          and "const resultCard = $('#cardResult');" in j
          and "openContextMenu('sgResultMenu'" in j
          and all(x in j for x in ("['复制结果', 'btnCopyResult']", "['复制失败清单', 'btnCopyFailed']",
                                   "['清空结果', 'btnClearResult']", "['重新试搜', 'btnTrial2']"))
          and "openCandidateMenu(c, x, y);" in j
          and "resultCard.addEventListener('contextmenu'" in j
          and "const appRoot = $('#app');" in j
          and "appRoot.addEventListener('contextmenu'" in j
          and "e.preventDefault();" in j)
    check("R15 候选右键：取消选中按状态禁用；试听按 URL 白名单判定（非 B站源如实提示）；整轮重搜单首并回填原行",
          "label: '取消选中', disabled: !selected" in j
          and "label: '在浏览器中试听此版本'" in j
          and "label: '重新试搜这首歌'" in j
          and "const BILI_PREVIEW_URL_RE = /^https:\\/\\/www\\.bilibili\\.com\\/video\\/BV[0-9A-Za-z]{10,32}$/;" in j
          and "const url = song && song.source ? String(song.source.canonical_url || '') : '';" in j
          and "label: '仅 B站 BV 链接可在浏览器试听', disabled: true" in j
          and "BILI_PREVIEW_URL_RE.test(url)" in j
          and "invokeOutcome('open_bili_preview', { url }, '已在浏览器中打开此版本')" in j
          and "async function retryTrialSong(c)" in j
          and "invoke('trial_dual', { songs: [input], options: sources })" in j
          and "lastTrial.items[idx] !== old || !row.isConnected" in j
          and "const newRow = buildTrialItem(item, idx);" in j
          and "row.replaceWith(newRow);" in j
          and "if (item.state === 'success' && item.chosen) {" in j
          and "picked[newRow.dataset.text || newInput] = item.chosen;" in j
          and "updateTrialSummary(lastTrial);" in j)
    check("R16 右键菜单材质随主题：磨砂/液态/云母各自底色与模糊，覆盖显式深色、系统深色与无障碍回退",
          all(x in j for x in ("const CTX_STYLE_ID = 'sg-context-menu-style';", "ensureContextMenuStyle();",
                               "--ctx-bg:linear-gradient(180deg,rgba(252,253,255,.90),rgba(240,244,249,.84));",
                               "html[data-material=\"liquid\"] .sg-context-menu{",
                               "backdrop-filter:blur(24px) saturate(1.5); color-scheme:light;",
                               "html[data-theme=\"dark\"][data-material=\"liquid\"] .sg-context-menu{",
                               "html[data-material=\"mica\"] .sg-context-menu{",
                               "--ctx-bg:linear-gradient(180deg,var(--acrylic-1),var(--acrylic-2));",
                               "html[data-material=\"mica\"] .sg-context-menu::before{",
                               "background-image:var(--acrylic-noise);",
                               "html[data-theme=\"dark\"][data-material=\"mica\"] .sg-context-menu{",
                               "html:not([data-theme=\"light\"]):not([data-material]) .sg-context-menu{",
                               "html:not([data-theme=\"light\"]):not([data-theme=\"dark\"])[data-material=\"liquid\"] .sg-context-menu{",
                               "html:not([data-theme=\"light\"]):not([data-theme=\"dark\"])[data-material=\"mica\"] .sg-context-menu{",
                               "@media (prefers-reduced-transparency:reduce){",
                               "--ctx-bg:var(--ctx-solid-bg)!important;",
                               "@media (forced-colors:active){"))
          and ".sg-context-menu" not in j[j.index("  const SEL = ["):j.index("  const CTX_STYLE_ID")])
    check("R17 全部确认/跳过未确认/单首重搜共用真实的 picked 与 skipped 状态，开始下载按状态过滤",
          all(x in j for x in (
              "picked[input] = target;", "skipped.delete(input);", "row.classList.add('done');",
              "if (target && confirmCandidate(target, songOfCandidate(target))) confirmed += 1;",
              "if (input && !picked[input]) skipped.add(input);",
              "const songs = allSongs.filter(x => !skipped.has(x));",
              "Array.from(new Set(songs)).filter(input => picked[input]).map(input => ({ input, song: picked[input] }));",
              "picked = {};", "skipped = new Set();", "if (it.state === 'success' && it.chosen && it.input) picked[it.input] = it.chosen;",
              "Math.min((it.candidates || []).length, CAND_LIMIT)")))
    progress_at = h.index('id="progress"')
    result_body_at = h.index('id="bodyResult"')
    result_box_at = h.index('id="resultBox"', result_body_at)
    summary_at = h.index('id="summary"', result_box_at)
    check("R18 匹配结果收起只隐藏列表主体，进度条与汇总仍保留",
          "bindFold('btnFoldResult', 'bodyResult', 'cardResult', '结果区')" in j
          and progress_at < result_body_at < result_box_at < summary_at
          and h.index("</div>", result_box_at) > result_box_at)
    check("R19 命令桥失败不再伪装成无返回：统一带标记的结果交由调用点显示真实原因",
          "const INVOKE_FAILURE = '__sgInvokeFailure';" in j
          and "return invokeFailure(cmd, detail);" in j and "return invokeFailure(cmd, '桌面命令桥不可用');" in j
          and "if (r && r.ok === true && !isInvokeFailure(r))" in j
          and "if (isInvokeFailure(res)) { setStatus(res.message); return; }" in j
          and "if (isInvokeFailure(res) || !res) { setStatus((res && res.message) || '下载失败（无返回）'); return; }" in j
          and "if (isInvokeFailure(res) || !res || typeof res !== 'object')" in j
          and "if (box) box.textContent = why;" in j
          and "const r = await invoke('reconcile_metadata_record', { outDir: d });" in j
          and "if (isInvokeFailure(r)) { setStatus(r.message); return; }" in j)
    conf = json.loads((_APP / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
    bundle = conf.get("bundle", {})
    app_conf = conf.get("app", {})
    check("R20 Tauri 配置：去掉写死的 localData 覆盖、多源 CLI 已内嵌不再 externalBin，保留前端目录",
          "appDirectoriesOverride" not in app_conf and "localData" not in app_conf
          and app_conf.get("withGlobalTauri") is True
          and conf.get("build", {}).get("frontendDist") == "../src"
          and "externalBin" not in bundle)
    nt = (_APP / "src-tauri" / "src" / "l1" / "netease_resolve.rs").read_text(encoding="utf-8")
    check("R21 下载链接缓存不存明文 Cookie，有过期清理与容量上限",
          "cookie.hash(&mut hasher);" in nt and "format!(\"{song_id}:{}:{:016x}\", levels.join(\",\"), hasher.finish())" in nt
          and "const DOWNLOAD_CACHE_MAX: usize = 256;" in nt
          and "cache.retain(|_, entry| entry.expires_at > now);" in nt
          and "cache.remove(&cached_key);" in nt)

    # ---------- S 第四档界面材质：棱光 · Rimlit Material ----------
    rimlit = js_template("RIMLIT_CSS")
    check("S1 棱光 · Rimlit Material 与磨砂/液态/云母并列，启停、白名单与持久化齐全",
          'data-material-val="rimlit">棱光 · Rimlit Material<' in h
          and all(x in j for x in ("const RIMLIT_STYLE_ID = 'sg-rimlit-material-style';",
                                   "const RIMLIT_CSS = `", "function startRimlit()", "function stopRimlit()",
                                   "else if (val === 'rimlit')", "val !== 'rimlit'", "savedMat !== 'rimlit'",
                                   "rimlitStyleEl.textContent = RIMLIT_CSS;",
                                   "document.documentElement.setAttribute('data-material', 'rimlit');",
                                   "rimlitStyleEl.remove()")))
    heads = []
    for m in re.finditer(r"([^{}]+)\{", re.sub(r"/\*[\s\S]*?\*/", "", rimlit)):
        head = m.group(1).strip()
        if head.startswith("@") or "%" in head or head in ("from", "to"):
            continue
        heads.append(head)
    check("S2 棱光规则全部限定在 data-material=rimlit，不污染前三档",
          bool(heads) and bool(rimlit)
          and all(x.startswith(':root:root[data-material="rimlit"]') for x in heads)
          and rimlit.count(':root:root[data-material="rimlit"]') > 100)
    check("S3 仅加材质、不把预览稿壁纸做成预设",
          "wallpaper_illust.jpg" not in rimlit and "wallpaper_illust.jpg" not in j
          and "wallpaper_illust.jpg" not in h and "wallpaper_illust.jpg" not in c
          and "--wall:var(--sg-wallpaper, var(--sg-body-bg))" in rimlit
          and ':root:root[data-material="rimlit"] body{' not in rimlit
          and "四种界面材质下都显示" in h and "四种界面材质下都显示" in j)
    check("S4 右键菜单与明暗主题覆盖棱光档",
          all(x in j for x in ('html[data-material="rimlit"] .sg-context-menu{',
                               'html[data-theme="dark"][data-material="rimlit"] .sg-context-menu{',
                               'html:not([data-theme="light"]):not([data-theme="dark"])[data-material="rimlit"] .sg-context-menu{')))

    # ---------- M 多源整合（7 源 / 歌词 / 装配 / 界面 / 能力标注 / 许可） ----------
    rs = lambda rel: (_APP / "src-tauri" / "src" / rel).read_text(encoding="utf-8")
    lib = rs("lib.rs")
    ports = rs("l4/ports.rs")
    cmds = rs("l5/commands.rs")
    cat = rs("l0/source_catalog.rs")
    lyr = rs("l1/netease_lyrics.rs")
    sidecar = rs("l1/music_dl_sidecar.rs")
    cap_doc = _APP / "docs" / "CAPABILITY.md"
    _fx = json.loads((_APP / "fixtures" / "go_baseline.json").read_text(encoding="utf-8"))
    build_doc = _fx["files"]["docs/BUILD.md"]
    contract_doc = _fx["files"]["docs/CONTRACT.md"]
    src_keys = ['bilibili', 'netease', 'qq', 'kugou', 'kuwo', 'migu', 'joox']
    qr_keys = ['netease', 'qq', 'qq_wx', 'kugou', 'bilibili']
    check("M1 L0 音源目录单一事实源：7 源 / 5 sidecar / 5 扫码 / 2 内置",
          "pub const SOURCES: [SourceInfo; 7]" in cat
          and "pub const SIDECAR_SEARCH_SOURCES: [&str; 5]" in cat
          and "pub const QR_SOURCES: [&str; 5]" in cat
          and all(('key: "%s"' % k) in cat for k in src_keys)
          and all(('"%s"' % k) in cat for k in qr_keys)
          and all(('key: "%s"' % k) not in cat for k in ("soda", "spotify", "jamendo", "apple", "qianqian", "fivesing"))
          and "pub fn route_of" in cat and "pub fn qualify" in cat and "pub fn upstream_id" in cat)
    check("M2 后端装配：AppState 换 SourceRouter、端口数如实同步",
          "pub linker: SourceRouter<BiliLinkResolver, NeteaseLinkResolver, MusicDlSidecar<InProcessRunner>>" in lib
          and "6 + self.linker.wired_count()" in lib
          and "for key in crate::l0::source_catalog::SIDECAR_SEARCH_SOURCES" in lib
          and "&SourceRouter<BiliLinkResolver, NeteaseLinkResolver, MusicDlSidecar<InProcessRunner>>" in lib)
    check("M3 L4 端口扩成多源路由，含 lyrics 转发与能力如实登记",
          "pub struct SourceRouter<B, N, X>" in ports
          and all(x in ports for x in ("fn link_for", "route_of(id)", "pub fn source_names",
                                       "pub fn resolver", "pub fn wired_count", "fn lyrics"))
          and "LinkResolver for SourceRouter" in ports
          and "impl<B, N, X: SourceResolver> SourceRouter<B, N, X>" in ports)
    check("M4 命令层：试搜/下载多源化 + 4 个新命令注册",
          "pub(crate) fn trial_multi_with" in cmds and "pub(crate) fn trial_dual_with" in cmds
          and "pub fn enabled(&self)" in cmds and "#[serde(flatten)]" in cmds
          and "state.resolver_for(key)" in cmds and "for key in &sources" in cmds
          and "route_of(&song.id)" in cmds
          and all(("pub fn " + x) in cmds for x in ("source_catalog", "import_source_cookie", "qr_start_multi", "qr_poll_multi"))
          and all(x in lib for x in ("import_source_cookie,", "qr_start_multi,", "qr_poll_multi,", "source_catalog,")))
    check("M5 补上纯 Rust 网易在线歌词，不再静默 Ok(None)",
          'pub const LYRIC_API: &str = "https://music.163.com/weapi/song/lyric"' in lyr
          and all(x in lyr for x in ("pub fn lyric_payload", "pub fn parse_lyric_json",
                                     "pub fn fetch_lyrics_with_transport", "pub fn fetch_netease_lyrics"))
          and "fn lyrics(&self, id: &str) -> Result<Option<String>, AppError>" in rs("l1/netease_resolve.rs")
          and "super::netease_lyrics::fetch_netease_lyrics" in rs("l1/netease_resolve.rs"))
    check("M6 L1 多源适配器：统一信封、命名空间、cookie 只传路径",
          "pub struct MusicDlSidecar<R: CommandRunner>" in sidecar
          and all(x in sidecar for x in ("pub fn call", "impl<R: CommandRunner> SourceResolver",
                                         "impl<R: CommandRunner> LinkResolver", "qualify(key, &raw.id)",
                                         "upstream_id(id)", "pub fn qr_create", "pub fn qr_check",
                                         'push(path.as_str())', "write_source_cookie"))
          and '"--cookie-file"' in sidecar)
    check("M7 界面：7 源开关 / 泛化标签 / 试听判定 / Cookie 与 5 扫码入口",
          "function collectSources()" in j and "const SOURCE_KEYS = [" in j
          and all(("'%s'" % k) in j for k in src_keys)
          and all(("'%s'" % k) in j for k in qr_keys)
          and "const STUB_RISK_KEYS" in j and "sg-src-extra" in j
          and "BILI_PREVIEW_URL_RE.test(url)" in j and "仅在浏览器试听" not in j
          and all(x in h for x in ("srcExtra", "srcCookieSel", "srcCookiePaste", "qrSourceSel",
                                   "btnImportSourceCookie", "btnQrLoginMulti", "qrDlgTitle"))
          and "invoke('source_catalog')" in j and "invoke('import_source_cookie'" in j
          and "invoke('qr_start_multi'" in j and "invoke('qr_poll_multi'" in j
          and "const sources = collectSources();" in j)
    check("M8 能力如实标注 + 上游 MIT 许可声明随包保留",
          cap_doc.is_file()
          and "空壳" in cap_doc.read_text(encoding="utf-8")
          and all(k in cap_doc.read_text(encoding="utf-8") for k in src_keys)
          and "MIT" in build_doc and "MIT" in contract_doc
          and "Copyright (c)" in (_APP / "LICENSE-UPSTREAM-MIT.txt").read_text(encoding="utf-8"))
    check("M9 内嵌工具与配置：无 externalBin，SIDECARS 空，内嵌模块与歌词模块在册",
          "externalBin" not in bundle
          and 'pub const SIDECARS: [&str; 0] = [];' in rs("l1/tools.rs")
          and "pub mod embedded_sidecar;" in rs("l1/mod.rs")
          and "pub mod music_dl_sidecar;" in rs("l1/mod.rs")
          and "pub mod netease_lyrics;" in rs("l1/mod.rs"))

    # ---------- T 独立听歌视图：真实 Web Audio 节点 / 命令接线 / 主题隔离 ----------
    player_js_path = _APP / "src" / "player.js"
    player_css_path = _APP / "src" / "player.css"
    pj = player_js_path.read_text(encoding="utf-8") if player_js_path.is_file() else ""
    pc = player_css_path.read_text(encoding="utf-8") if player_css_path.is_file() else ""
    check("T1 独立听歌大界面与下载界面分离：不改变默认页，显式入口与返回按钮齐全",
          bool(pj) and bool(pc)
          and '<script type="module" src="./main.js"></script>' in h
          and '<script type="module" src="./player.js"></script>' in h
          and h.index('href="./style.css"') < h.index('href="./player.css"') < h.index('</head>')
          and all(x in h for x in ('id="downloadView"', 'id="playerView" class="sg-player" hidden>',
                                   'id="btnJumpPlayer"', 'id="btnBackDownload"', 'id="btnGear"', 'id="plBtnSettings"')))
    check("T2 声音由真实 audio 节点输出：先取链再设置音源，play 成功后才标播放态，失败如实提示",
          '<audio id="plAudio" preload="metadata"></audio>' in h
          and all(x in pj for x in ("audio = el || byId('plAudio');", "await rawInvoke('player_resolve', { id: track.id })",
                                    "audio.src = toPlayableUrl(resolved.value.url);", "await audio.play();", "audio.pause();",
                                    "audio.currentTime = target;", "audio.volume = state.volume;",
                                    "audio.muted = state.muted;", "audio.playbackRate = state.rate;",
                                    "setAudioPhase('playing');", "播放失败：' + reason"))
          and pj.index("audio.src = toPlayableUrl(resolved.value.url);") < pj.index("await audio.play();") < pj.index("setAudioPhase('playing');")
          and "rawInvoke('stream_proxy')" in pj and "resolved.delete(track.id)" in pj
          and "new Audio(" not in pj and "const AudioContext" not in pj)
    check("T3 音乐层 33 条命令全部前端接线，35 条均在后端注册，未使用的仅两条冗余查询",
          all(cmd in rs("l5/music_commands.rs") for cmd in (
              "favorite_list", "library_ready", "library_stats", "player_lyrics", "player_media_session",
              "player_mpris", "player_next", "player_pause", "player_play", "player_prev", "player_resolve",
              "player_seek", "player_set_queue", "player_set_rate", "player_set_repeat", "player_set_shuffle",
              "player_set_volume", "player_state", "player_stop", "stream_proxy", "playlist_add_track", "playlist_create",
              "playlist_delete", "playlist_list", "playlist_remove_track", "playlist_rename", "playlist_to_queue"))
          and all(x in pj for x in ("'favorite_remove' : 'favorite_add'", "'playlist_export_xspf' : 'playlist_export_m3u8'",
                                    "'playlist_import_xspf' : 'playlist_import_m3u8'", "rawInvoke('trial_dual'"))
          and "invoke('favorite_has'" not in pj and "invoke('playlist_detail'" not in pj
          and "pub mod music_commands;" in rs("l5/mod.rs") and "use l5::music_commands::*;" in lib
          and all(c in lib for c in ("player_set_queue", "player_resolve", "playlist_import_m3u8", "library_ready")))
    check("T4 显式控件：一键播放/播放暂停合一/停止/上下首/跳转/音量/倍速/循环/随机/收藏/歌单/导出等按钮均存在且有绑定",
          all(('id="' + bid + '"') in h for bid in (
              "plBtnPlaySelected", "plPlayAllBar", "plBtnFavToggle", "plBtnPlay",
              "plBtnStop", "plBtnPrev", "plBtnNext", "plBtnCreatePlaylist", "plBtnRenamePlaylist", "plBtnDeletePlaylist",
              "plBtnRemoveFromPlaylist", "plBtnPlayPlaylist", "plBtnExportXspf", "plBtnAddToPlaylistCurrent",
              "plBtnCoverFromTrack", "plBtnUploadCover", "plBtnCreateFolder", "plBtnDockToggle", "plBtnUploadFolderCover",
              "plPlaylistCoverFile", "plFolderCoverFile", "plMyPlaylists", "plFolderGrid", "plFolderPanel",
              "plAddToPlaylistMenu", "plFavFolderMenu", "plDetailPage", "plBtnOpenDetail",
              "plBtnCloseDetail", "plBtnDetailDockToggle", "plDetailLyrics", "plDetailMeta",
              "plBtnExportM3u8", "plBtnImportXspf", "plBtnImportM3u8", "plBtnShuffle",
              "plBtnMute", "plBtnSyncState", "plBtnMediaSession", "plBtnMpris"))
          and all(("on('" + bid + "'") in pj for bid in (
              "plBtnPlaySelected", "plBtnFavToggle", "plBtnPlay", "plBtnStop", "plBtnPrev", "plBtnNext",
              "plBtnCreatePlaylist", "plBtnCreateFolder", "plBtnDockToggle", "plBtnAddToPlaylistCurrent", "plBtnExportXspf", "plBtnImportM3u8",
              "plBtnOpenDetail", "plBtnCloseDetail", "plBtnDetailDockToggle",
              "plBtnShuffle", "plBtnMute", "plBtnSyncState", "plBtnMediaSession", "plBtnMpris",
              "plSeek", "plVolume", "btnJumpPlayer", "btnBackDownload"))
          and 'data-tip="一键播放"' in h and 'plBtnSearchAndPlay' not in h
          and 'plBtnLyrics' not in h and 'plBtnFavSelected' not in h and 'plBtnUnfavSelected' not in h
          and '自建歌单' not in h and 'id="plNavPlaylists" data-lib-tab="playlists">我的歌单</button>' in h)
    check("T4b 一键播放只在前三个列表生效，播放当前列表全部候选项",
          all(x in pj for x in ("const PLAY_ALL_TABS = ['results', 'queue', 'favorites'];",
                                "function playAllInCurrentList()", "return startQueue(rows.slice(), 0);",
                                "on('plBtnPlaySelected', 'click', playAllInCurrentList);",
                                "playAllBar.hidden = !['results', 'queue', 'favorites'].includes(state.activeTab);")))
    check("T21 播放/暂停统一为单一原生切换按钮，双态图标/样式与 aria-pressed 同步（WAI-ARIA APG、WCAG 2.5.8）",
          'id="plBtnPause"' not in h
          and 'id="plBtnPlay"' in h and "pl-play-toggle" in h
          and 'data-state="paused"' in h and 'aria-pressed="false"' in h
          and 'href="#ico-play"' in h and 'href="#ico-pause"' in h
          and "btn.dataset.state = playing ? 'playing' : 'paused'" in pj
          and "btn.setAttribute('aria-pressed', playing ? 'true' : 'false')" in pj
          and "setIcoLabel(btn, playing ? '暂停' : '播放')" in pj
          and "state.phase === 'playing' && !audio.paused" in pj
          and "await handlePause(); return;" in pj
          and '[data-state="playing"]' in pc and ".pl-ico-pause" in pc
          and '52px' in pc)
    check("T5 双界面共用原有四档材质且样式隔离，不套用参考稿暗色霓虹皮肤",
          all(x in pc for x in ("#downloadView[hidden],#playerView[hidden],#playerView [hidden]{display:none!important}",
                                "#playerView", "#playerView .sg-card", "#playerView .sg-btn", "prefers-reduced-motion", "forced-colors"))
          and all(x in h for x in ('data-material-val="matte"', 'data-material-val="liquid"', 'data-material-val="mica"', 'data-material-val="rimlit"'))
          and all(x in j for x in ("const MATERIAL_KEY = 'sg_material'", "document.documentElement.setAttribute('data-material'", "document.getElementById('app')"))
          and all(x in pj for x in ("byId('downloadView')", "byId('playerView')", "on('btnJumpPlayer'", "on('btnBackDownload'", "on('plBtnSettings'", "rawInvoke('player_media_session')", "rawInvoke('player_mpris')", "navigator.mediaSession"))
          and all((x not in rs("lib.rs")) for x in ("rodio::", "cpal::", "windows::Media::"))
          and all(x not in (_APP / "src-tauri" / "Cargo.toml").read_text(encoding="utf-8").lower() for x in ("rodio", "cpal", "winrt")))
    check("T6 修正与边界同步：清空队列后后端也清空；重新进入不取消加载；随机顺序可循环；文档不再声称前端未接",
          all(x in pj for x in ("async function clearQueue()", "rawInvoke('player_set_queue', { tracks: [], start: null })"))
          and all(x in rs("l0/library.rs") for x in ("(pos + 1) % self.shuffle_order.len()", "fn next_track", "fn previous_track"))
          and "本轮禁止改 main.js/index.html" not in cap_doc.read_text(encoding="utf-8")
          and "前端尚未调用" not in (_APP / "docs" / "PLAYER_CONTRACT.md").read_text(encoding="utf-8")
          and "不改 UI" not in (_APP / "docs" / "PLAYER_CONTRACT.md").read_text(encoding="utf-8"))
    unresolved_vars = [v for v in set(re.findall(r"var\((--[a-z0-9-]+)", pc)) if v not in set(re.findall(r"(--[a-z0-9-]+)\s*:", c + pc + j + h))]
    check("T7 播放器无未定义主题变量；复用主程序四档材质类而非另抄皮肤",
          not unresolved_vars
          and all(x in j for x in ("val !== 'matte' && val !== 'liquid' && val !== 'mica' && val !== 'rimlit'",
                                     "savedMat !== 'matte' && savedMat !== 'liquid' && savedMat !== 'mica' && savedMat !== 'rimlit'"))
          and not re.search(r"(?:^|\n)\s*:root\s*\{", pc)
          and all(x in pc for x in ("var(--sg-text)", "var(--sg-muted)", "var(--sg-primary)"))
          and not any(x in pc for x in ("linear-gradient(135deg,#ff00", "backdrop-filter:blur(30px) saturate(200%)")))

    make_row = pj[pj.index("function makeRow(track, index) {"):]
    make_row = make_row[:make_row.index("\nfunction ", 1)] if "\nfunction " in make_row[1:] else make_row
    cover_impl = pj[pj.index("function coverFor(track) {"):pj.index("function renderNowPlaying()")]
    check("T8 两模式结果封面同源：协议相对地址补 https、经本地代理与占位回退，播放重绘不清除正在播放封面",
          all(x in j for x in (
              "function ensureResultCoverProxy()", "invoke('stream_proxy')",
              "r.ok === true", "/^http:\\/\\/127\\.0\\.0\\.1:(\\d+)$/.exec(r.base)",
              "/^[0-9a-f]{6,128}$/i.test(r.token)", "function resultCoverUrl(value)",
              "if (!url) return '';", "sgCoverProxy.base + '/' + sgCoverProxy.token + '?u=' + encodeURIComponent(url)",
              "sgCoverProxyPromise = null;", "if (!sgCoverProxy) sgCoverProxyPromise = null;",
              "const SG_THUMB_NOTE_SVG =", "SG_PLAY_ICON_SVG =",
              "'<span class=\"sg-thumb sg-cand-thumb\" aria-hidden=\"true\">' + SG_THUMB_NOTE_SVG + '<img alt=\"\" loading=\"lazy\" decoding=\"async\" draggable=\"false\"></span>'",
              "const src = resultCoverUrl(c.cover);", "img.addEventListener('load', () => img.classList.add('is-loaded'), { once: true });",
              "img.addEventListener('error', () => img.classList.remove('is-loaded'), { once: true });",
              "if (img.complete && img.naturalWidth > 0) img.classList.add('is-loaded');"))
          and j.count("await ensureResultCoverProxy();") >= 2
          and all(x in pj for x in ("function normalizeCoverUrl(value)", "function playableCoverUrl(value)",
              "function makeThumb(track)", "box.className = 'sg-thumb pl-row-thumb'", "box.innerHTML = THUMB_NOTE_SVG;",
              "img.alt = '';", "img.loading = 'lazy';", "img.decoding = 'async';", "img.draggable = false;",
              "img.addEventListener('load', () => img.classList.add('is-loaded'), { once: true });",
              "img.addEventListener('error', () => img.classList.remove('is-loaded'), { once: true });",
              "btn.appendChild(makeThumb(track));", "inactive.src = toPlayableUrl(url);",
              "if (inactive.complete && inactive.naturalWidth > 0) { showInactive(); return; }",
              "artwork: playableCoverUrl(track.cover) ? [{ src: playableCoverUrl(track.cover) }] : []",
              "ensureStreamProxy().then(() => renderAll());"))
          and "coverUrl: ''" in pj and "coverToken: 0" in pj
          and "if (url === state.coverUrl && active) {" in cover_impl
          and "if (!active) box.classList.remove('has-cover');" in cover_impl
          and "state.coverToken === token" in cover_impl
          and "<img id=\"plCoverNext\" alt=\"\" aria-hidden=\"true\">" in h
          and all(x in pc for x in (".sg-thumb{", ".sg-thumb>svg{", ".sg-thumb>img{", ".sg-thumb>img.is-loaded{opacity:1}",
                                      ".sg-cand .sg-cand-artist{", ".sg-cand .sg-cand-count{",
                                      ".pl-cover img.is-active{opacity:1}", ".pl-row.is-current .pl-row-thumb{"))
          and ".pl-cover.has-cover img{opacity:1}" not in pc)
    check("T9 两模式返回结果都有独立纯图形直接播放按钮：原生 button、可访问名称、不嵌套、不误触选择",
          "SG_PLAY_ICON_SVG = '<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\"><path fill=\"currentColor\" d=\"M8 5v14l11-7z\"/></svg>';" in j
          and "'<button type=\"button\" class=\"sg-btn sg-btn-sm sg-icon-btn sg-cand-play\">' + SG_PLAY_ICON_SVG + '</button></div>';" in j
          and all(x in j for x in ("const playBtn = e.target.closest('.sg-cand-play');", "e.preventDefault();", "e.stopPropagation();",
                                    "const song = trialCandidateSong(playBtn.closest('.sg-cand'));",
                                    "await api.playSong(song);", "play.setAttribute('aria-label', label);", "play.title = label;",
                                    "const label = '直接播放：' + title + (artist ? ' — ' + artist : '');"))
          and "resBox.addEventListener('click', async e => {" in j
          and "window.SGPlayer = Object.freeze({ playSong: playSongFromDownload });" in pj
          and all(x in pj for x in ("async function playTrackFromList(id)", "async function playSongFromDownload(song)",
              "if (state.activeTab === 'favorites') {", "return await startQueue(rows.slice(), index);",
              "if (!track.id || !track.title) {", "showPlayer();", "return await startQueue([track], 0);"))
          and all(x in make_row for x in ("const wrap = document.createElement('div');", "wrap.className = 'pl-row-wrap';",
              "wrap.setAttribute('role', 'listitem');", "const btn = document.createElement('button');", "btn.type = 'button';",
              "const play = document.createElement('button');", "play.type = 'button';",
              "play.className = 'sg-btn sg-btn-sm sg-icon-btn pl-row-play';", "play.setAttribute('aria-label', label);", "play.title = label;",
              "M8 5v14l11-7z", "wrap.appendChild(btn);", "wrap.appendChild(actions);"))
          and "btn.appendChild(play)" not in pj
          # APG combobox 选项合法使用 aria-selected；列表行/单击选中机制不得复活。
          and "aria-selected" not in make_row
          and all("sg-combobox" in ln or '[role="option"]' in ln or "getAttribute('aria-selected')" in ln
                  or "setAttribute('aria-selected'" in ln for ln in pj.split("\n") if "aria-selected" in ln)
          and all(x in pj for x in ("e.target.closest('.pl-row-play')", "if (e.detail > 1) return;",
              "if (id) playTrackFromList(id);", "if (e.target.closest('.pl-row-dl'))", "if (e.target.closest('.pl-row-fav'))",
              "if (e.target.closest('.pl-row-play')) return;", "playTrackFromList(row.dataset.id);"))
          and "state.selected" not in pj and "selectedTracks" not in pj)
    mf_doc = (_APP / "docs" / "MUSIC_FEATURES.md").read_text(encoding="utf-8")
    check("T10 图标与封面遵循目标尺寸、可访问名称、解码切换与回退；文档列明资料与未实机验证边界",
          all(x in pc for x in ("flex:0 0 44px;width:44px;height:44px;min-width:44px;min-height:44px;",
              "sg-icon-btn.sg-icon-btn:focus-visible", ".sg-cand .sg-cand-play{flex:0 0 44px}",
              "prefers-reduced-motion:reduce", ".sg-thumb>img,.sg-icon-btn{transition:none}", "CanvasText"))
          and all(x in pj for x in ("aria-hidden=\"true\" focusable=\"false\"", "inactive.decode().then(showInactive)",
                                     "if (inactive.complete && inactive.naturalWidth > 0) { showInactive(); return; }",
                                     "inactive.onload = showInactive;", "inactive.onerror = failInactive;"))
          and all(x in mf_doc for x in ("直接播放", "双槽", "44", "WCAG", "aria-label", "decode()", "ryos", "未在同一会话中人工听音",
              "w3.org/WAI/WCAG22/Understanding/target-size-enhanced", "w3.org/WAI/ARIA/apg/patterns/button",
              "developer.mozilla.org/en-US/docs/Web/API/HTMLImageElement/decode", "github.com/ryokun6/ryos/pull/1263")))

    pj = (_APP / "src" / "player.js").read_text(encoding="utf-8")
    ic = (_APP / "src" / "icon-buttons.css").read_text(encoding="utf-8")
    cmds = (_APP / "src-tauri" / "src" / "l5" / "commands.rs").read_text(encoding="utf-8")
    lib = (_APP / "src-tauri" / "src" / "lib.rs").read_text(encoding="utf-8")
    check("T11 失效 Cookie 禁止勾选蓝框；磁盘登录校验后才解锁",
          "const valid = has && probed && isLogin;" in j
          and "sw.checked = valid; sw.disabled = !valid;" in j
          and "wrap.classList.toggle('is-disabled', !valid);" in j
          and "未登录或登录态已失效" in j
          and "if (sw.disabled) return;" in j)
    check("T12 其他源扫码走 Rust 进程内 sidecar，不再裸名找 music-dl-sidecar",
          "fn multi_adapter(source: &str, _state: &AppState) -> MusicDlSidecar<InProcessRunner>" in cmds
          and "InProcessRunner::default()," in cmds
          and "crate::l1::embedded_sidecar::ensure_program()" in cmds
          and "resolve_program(\"music-dl-sidecar\")" not in cmds
          and "pub fn qr_start_multi(source: String, state: State<'_, AppState>)" in cmds
          and "pub fn qr_poll_multi(source: String, key: String, state: State<'_, AppState>)" in cmds
          and 'pub const RUST_IN_PROCESS_PROGRAM: &str = "rust://music-dl-sidecar-rs"' in (_APP / "src-tauri" / "src" / "l1" / "embedded_sidecar.rs").read_text(encoding="utf-8"))
    check("T13 账号登录合入单个折叠框：Cookie 下拉覆盖 7 源、扫码下拉覆盖 5 源、粘贴即导入与文件导入共用入口",
          h.count('class="sg-sec">') >= 1
          and '<div class="sg-sec">账号登录</div>' in h
          and 'id="srcCookieSel"' in h and 'id="srcCookiePaste"' in h
          and 'id="qrSourceSel"' in h and 'id="btnImportSourceCookie"' in h
          and '<div class="sg-sec">B 站登录</div>' not in h
          and '<div class="sg-sec">网易云登录</div>' not in h
          # 原生 select 已换 APG combobox：动态选项由 fillComboboxList 生成 li[role=option]
          and "fillComboboxList(cookieSel, SOURCE_KEYS.map(k => [k," in j
          and 'fillComboboxList(qrSel, QR_SOURCE_KEYS.map(k => [k,' in j
          and '<li role="option" data-value="' in j and 'aria-selected="' in j
          and "cookieSel.innerHTML" not in j and "qrSel.innerHTML" not in j
          and "'import_netease_cookie_text'" in j
          and "pub fn import_netease_cookie_text(text: String) -> CommandOutcome" in cmds
          and "import_netease_cookie_text," in lib)
    check("T14 移除曲库作者优先开关，B站源始终优先曲库命名",
          "swBiliMusic" not in h and "swBiliMusic" not in j
          and "biliMusic: true" in j
          and "options: { biliQuality, neteaseQuality" in j)
    check("T15 云母/棱光四材质折叠箭头统一 SVG 倒三角，且设置弹窗折叠框不叠第二层毛玻璃",
          h.count('<svg class="sg-fold-arrow"') == 3
          and '<span class="sg-fold-arrow"' not in h
          and '#ico-chevron-up' in h
          and ".sg-fold-arrow{" in ic and ".sg-fold.open .sg-fold-arrow{transform:rotate(0deg)}" in ic
          and ".sg-dlg-settings .sg-fold{" in ic and "backdrop-filter:none" in ic)
    check("T16 音源一栏排齐、去「接口有」字样与右侧提示、全选按钮在收起左侧",
          "sg-sources-row" in h and "#srcExtra" in ic
          and "（接口有）" not in j and "标注「接口有」" not in h
          and "默认 B站 / 网易，其余按需勾选" not in h
          and h.index('id="btnSelectAllSources"') < h.index('id="btnFoldSettings"')
          and "'#btnSelectAllSources'" in j and "已全选 " in j)
    check("T17 设置弹窗内聚焦不越界：内描边、禁蓝色外发光与折叠图标滤镜",
          ".sg-dlg-settings .sg-input:focus-visible{" in ic
          and "outline-offset:-2px;box-shadow:none" in ic
          and ".sg-dlg-settings .sg-ico-btn.on .sg-ico{filter:none}" in ic)
    from PIL import Image
    im = Image.open(_ICON).convert("RGBA")
    px = im.load()
    border_cols = {5, 6, 153, 154}
    border_rows = {152, 153}
    guide = sum(1 for y in range(im.height) for x in range(im.width)
                if (x in border_cols or y in border_rows) and 0 < px[x, y][3] < 160
                and abs(px[x, y][0] - px[x, y][1]) < 14 and abs(px[x, y][1] - px[x, y][2]) < 14
                and px[x, y][0] > 175)
    avatar = sum(1 for y in range(20, 140) for x in range(20, 140) if px[x, y][3] > 180)
    check("T18 小球位图四边参考线已清除、人物主体保持完整",
          im.size == (160, 160) and guide == 0 and avatar > 5000,
          "guide=%d avatar=%d" % (guide, avatar))

    print("-" * 60)
    if FAILS:
        print("失败 %d 项：%s" % (len(FAILS), ", ".join(FAILS)))
        return 1
    print("全部通过（Tauri 新前端静态等价断言）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
