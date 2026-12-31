#!/usr/bin/env python3
"""本轮截图问题静态断言：音源选中泛光 / 细滚动条 / 侧栏码率 / 详情页唱片 / 迷你窗口回滚 / 材质分帧。

权威口径：WCAG 1.4.1 Use of Color / 1.4.11 Non-text Contrast、WAI-ARIA APG Toggle Button、
WCAG 2.2.2 Pause Stop Hide、Apple HIG Motion、MDN CSS scrollbar 伪元素与 Pointer Events、
Tauri v2 Window Management、Docs-as-Code（修复与说明同代）。
"""
import re
import sys
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)[:300]) if (detail and not cond) else ''))


def read(p):
    return (_APP / p).read_text(encoding='utf-8')


def main():
    ic = read('src/icon-buttons.css')
    st = read('src/style.css')
    pc = read('src/player.css')
    mj = read('src/main.js')
    pj = read('src/player.js')
    hh = read('src/index.html')
    dc = read('src-tauri/src/l5/desktop_commands.rs')
    doc = read('docs/本轮截图问题修复说明.md')

    # ---- 1. 音源选中态：蓝色泛光 + 未选中中性，且能压过液态材质高特异性覆盖 ----
    sel = re.search(r'\.pl-chips \.sg-qopt\.on,([\s\S]*?)\{([\s\S]*?)\}', ic)
    check('U01 选中态规则覆盖 html[data-material] 与 html[data-theme] 组合',
          bool(sel) and 'html[data-material] .pl-chips .sg-qopt.on' in sel.group(1)
          and 'html[data-theme] .pl-chips .sg-qopt.on' in sel.group(1))
    check('U02 选中态为蓝色渐变 + 白色字 + 蓝色泛光（非纯色/无光晕）',
          bool(sel) and 'color:#fff' in sel.group(2)
          and 'linear-gradient(180deg,#3AA7FF' in sel.group(2)
          and '0 0 0 3px var(--sg-primary-soft)' in sel.group(2)
          and '0 0 16px 2px rgba(0,120,255,.45)' in sel.group(2))
    check('U03 未选中态回主题文字色与中性底色，深色玻璃档另有可读兜底',
          '.pl-chips .sg-qopt:not(.on):not(.is-locked)' in ic
          and 'color:var(--sg-text);background:var(--sg-surface)' in ic
          and 'html[data-material="liquid"][data-theme="dark"] .pl-chips .sg-qopt:not(.on):not(.is-locked)' in ic)
    check('U04 选中态 hover 不掉蓝、材质反射贴图在选中态关闭、锁定态不泛光、高对比降级',
          '.pl-chips .sg-qopt.on:hover' in ic
          and '.pl-chips .sg-qopt.on::after' in ic and 'opacity:0;' in ic
          and '.pl-chips .sg-qopt.is-locked' in ic
          and '@media (forced-colors: active)' in ic and 'background:Highlight;box-shadow:none}' in ic and 'border-color:Highlight;' in ic)
    # 特异性实算：选中态 0,4,1 必须 > 液态覆盖 0,2,1
    check('U05 特异性实算：选中规则压过 html[data-material="liquid"] .sg-qopt 覆盖',
          'html[data-material] .pl-chips .sg-qopt.on' in ic
          and 'html[data-material="liquid"] .sg-qopt,' in mj
          and not re.search(r'html\[data-material="liquid"\] \.pl-chips \.sg-qopt\.on\s*\{[^}]*background:linear-gradient\(180deg,rgba\(190,215,245', ic))
    check('U06 aria-pressed 语义仍由 buildSourceChips / renderAll 同步',
          "b.setAttribute('aria-pressed'," in pj
          and "b.classList.toggle('on', on); b.setAttribute('aria-pressed', on ? 'true' : 'false');" in pj)

    # ---- 2. 细滚动条：5px 默认 + 交互期 10px ----
    check('U07 默认滚动条为原 10px 的一半，且 thumb border 同步收窄',
          '::-webkit-scrollbar{width:10px;height:10px}' in st
          and '::-webkit-scrollbar{width:5px;height:5px}' in ic
          and '::-webkit-scrollbar-thumb{border:1px solid transparent;border-radius:99px}' in ic)
    check('U08 点击/拖动（sg-scroll-active）恢复原尺寸与原 thumb border',
          'html.sg-scroll-active::-webkit-scrollbar{width:10px;height:10px}' in ic
          and 'html.sg-scroll-active::-webkit-scrollbar-thumb{border:3px solid transparent}' in ic)
    check('U09 Pointer Events 命中滑条边缘才挂类，松手/取消/失焦即移除',
          'function initScrollbarInteraction()' in mj
          and "document.addEventListener('pointerdown'" in mj
          and "root.classList.add('sg-scroll-active')" in mj
          and "['pointerup', 'pointercancel', 'blur']" in mj
          and 'initScrollbarInteraction();' in mj
          and "cs.overflowY === 'auto' || cs.overflowY === 'scroll'" in mj)
    check('U10 Firefox 走 scrollbar-width:thin，不改生成产物 style.css',
          '@supports (scrollbar-width:thin){ html{scrollbar-width:thin} }' in ic
          and '由 theme.py + style.py 原样生成' in st)

    # ---- 3. 「正在播放」侧栏码率 ----
    check('U11 侧栏新增独立码率行，默认如实写「码率未知」',
          'id="plNowBitrate"' in hh and '码率：码率未知' in hh
          and hh.index('id="plAudioMeta"') < hh.index('id="plNowBitrate"'))
    check('U12 码率与详情页/条目同口径，解析结果可兜底，缺值不伪造',
          'function updateNowBitrate(resolved)' in pj
          and "Number(resolved.bitrate) > 0" in pj
          and "'码率：' + (b > 0 ? b + ' kbps' : '码率未知')" in pj
          and "updateNowBitrate(resolved);" in pj and "  updateNowBitrate();" in pj
          and "setMeta('plMetaBitrate'," in pj
          and "Number(track.bitrate) > 0 ? Number(track.bitrate) + ' kbps' : '码率未知'" in pj)

    # ---- 4. 详情页封面不再「滚木」 ----
    # 用户澄清「滚木」指桌面歌词白框，并明确要求唱片能旋转；本代次改为
    # 「旋转但暂停保持角度」：MDN animation-play-state 语义，不重建 animation。
    # 用户澄清「滚木」指桌面歌词白框，并明确要求唱片能旋转；本代次改为
    # 「旋转但暂停保持角度」：MDN animation-play-state 语义，不重建 animation。
    _reduced = ic[ic.find('@media (prefers-reduced-motion: reduce)'):] if '@media (prefers-reduced-motion: reduce)' in ic else ''
    check('U13 唱片旋转只由 animation-play-state 控制，暂停保持角度不复位',
          '.pl-detail-cover #plDetailCover{' in ic
          and 'animation:pl-vinyl-spin 12s linear infinite;animation-play-state:paused' in ic
          and '#playerView.is-playing .pl-detail-cover #plDetailCover,' in ic
          and '.pl-detail.is-playing .pl-detail-cover #plDetailCover{animation-play-state:running}' in ic
          and 'will-change:transform' in ic
          and '.pl-detail-cover #plDetailCover{animation:none' not in ic.replace(_reduced, '')
          and 'animation:none!important' in _reduced)
    check('U13b 唱针位于上层、收在卡内、播放落到唱片外沿，reduced-motion 停转',
          '.pl-detail-cover .pl-vinyl-tonearm{' in ic and 'z-index:4' in ic
          and 'height:32%' in ic and 'transform:rotate(-30deg)' in ic
          and 'transform:rotate(-11deg)' in ic
          and 'pointer-events:none' in ic
          and '@media (prefers-reduced-motion: reduce)' in ic
          and 'animation:none!important' in ic)
    check('U14 沟纹环与封面同速旋转，reduced-motion 下整体停转',
          '.pl-detail-cover .pl-vinyl-disc{' in ic
          and 'animation:pl-vinyl-spin 12s linear infinite;animation-play-state:paused' in ic
          and '.pl-detail.is-playing .pl-detail-cover .pl-vinyl-disc{animation-play-state:running}' in ic
          and 'aria-hidden="true"' in hh)
    check('U15 player.css 原有旋转定义仍在（本修法为覆盖层，不改生成产物）',
          'animation:pl-vinyl-spin 9s linear infinite' in pc and '@keyframes pl-vinyl-spin' in pc)

    # ---- 5. 迷你窗口失败回滚 / 材质纹理分帧 ----
    check('U16 迷你进入失败整体回滚并清 flag，成功才写快照',
          'fn best_effort(' in dc and 'best_effort("回滚尺寸"' in dc
          and 'best_effort("回滚边框"' in dc and 'best_effort("回滚缩放"' in dc
          and '已回滚' in dc and '*lock(flag()) = true;' in dc
          and '*lock(saved()) = Some(snap);' in dc
          and not re.search(r'\*flag\(\) = ', dc))
    check('U17 迷你退出失败保留 flag/快照可重试，成功才清',
          'let snap = lock(saved()).clone();' in dc
          and '仍保持迷你态' in dc and '*lock(flag()) = false;' in dc
          and '*lock(saved()) = None;' in dc)
    check('U18 前端失败给出可见提示且状态/浮层保持一致',
          "setOutput(msg, 'error');" in pj
          and "if (typeof window.setStatus === 'function') window.setStatus(msg);" in pj
          and "renderAppleMini(); // 状态不变" in pj)
    check('U19 材质引擎分帧生成纹理、跳过隐藏容器，避免视图尺寸变化长任务卡死',
          'const MAX_NEW_TEX_PER_FRAME = 6;' in mj
          and 'if (made >= MAX_NEW_TEX_PER_FRAME) { deferred = true; return; }' in mj
          and 'if (deferred) schedule();' in mj
          and 'if (!g.getClientRects().length) return;' in mj)

    # ---- 6. 说明文档 ----
    check('U20 修复说明登记社区依据、七项问题与信息不足边界',
          all(x in doc for x in ('WCAG', 'WAI-ARIA', 'Apple HIG', 'MDN', 'Tauri', '信息不足',
                                '蓝色泛光', '细滚动条', '码率', '滚木', '迷你模式', '紧凑视图')))

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('本轮截图问题静态断言全部通过（%d 项）' % len(PASS))
    return 0


if __name__ == '__main__':
    sys.exit(main())
