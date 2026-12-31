#!/usr/bin/env python3
"""本轮四项改造的交叉静态断言：sidecar 内置 / tooltip 裁剪 / 图2 文字还原 / 图3 音质补齐。
以 7 源版最新事实为准，只核对源码可证的结构与契约。"""
import json
import re
import sys
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
PASS, FAILS = [], []


def check(name, cond, detail=''):
    (PASS if cond else FAILS).append(name)
    print(('PASS  ' if cond else 'FAIL  ') + name + ((' | ' + str(detail)) if (detail and not cond) else ''))


def read(rel):
    return (_APP / rel).read_text(encoding='utf-8')


def main():
    conf = json.loads(read('src-tauri/tauri.conf.json'))
    lib = read('src-tauri/src/lib.rs')
    cmd = read('src-tauri/src/l5/commands.rs')
    tools = read('src-tauri/src/l1/tools.rs')
    embed = read('src-tauri/src/l1/embedded_sidecar.rs')
    l1mod = read('src-tauri/src/l1/mod.rs')
    catalog = read('src-tauri/src/l0/source_catalog.rs')
    h = read('src/index.html')
    js = read('src/main.js')
    pjs = read('src/player.js')
    css = read('src/icon-buttons.css')
    cap = read('docs/CAPABILITY.md')

    # ---- E 内嵌 ----
    check('E1 bundle 不再声明 externalBin', 'externalBin' not in conf.get('bundle', {}))
    check('E2 SIDECARS 为空且单测同步',
          'pub const SIDECARS: [&str; 0] = [];' in tools and 'sidecar_list_empty_after_embedded' in tools)
    check('E3 内嵌模块在 L1 注册', 'pub mod embedded_sidecar;' in l1mod)
    check('E4 编译期字节注入与 binaries 目录彻底移除',
          'include_bytes!' not in embed and 'EMBEDDED_BYTES' not in embed
          and not (_APP / 'src-tauri/binaries').exists()
          and not list(_APP.rglob('*.exe')))
    check('E5 平台守卫删除，诊断不再声称仅 Windows x86_64 MSVC 可用',
          'all(windows, target_arch = "x86_64", target_env = "msvc")' not in embed
          and '内嵌 sidecar 仅提供 x86_64-pc-windows-msvc 构建' not in embed
          and 'Rust 进程内实现' in embed)
    check('E6 释放 API 不保留死代码，只留进程内装配标识与诊断',
          all(x not in embed for x in ('.part', 'std::fs::write(&tmp', 'std::fs::rename(&tmp, &dest)',
                                      'pub fn needs_write', 'pub fn ensure_at', 'needs_write('))
          and 'pub const RUST_IN_PROCESS_PROGRAM: &str = "rust://music-dl-sidecar-rs"' in embed
          and 'pub fn ensure_program() -> String' in embed
          and 'pub fn status_text() -> String' in embed)
    check('E7 AppState 装配走进程内 runner 且只取装配标识',
          'crate::l1::embedded_sidecar::ensure_program()' in lib
          and 'InProcessRunner::default()' in lib
          and 'use crate::l1::rust_sidecar_runner::InProcessRunner;' in lib
          and 'resolve_program("music-dl-sidecar")' not in lib.split('impl Default for AppState')[1].split('impl AppState')[0])
    check('E8 诊断如实标注 Rust 进程内实现',
          'crate::l1::embedded_sidecar::status_text()' in lib
          and '多源能力：已内嵌主程序（Rust 进程内实现）' in embed)
    check('E9 运行态与编译期 exe 全清、Go 残留为 0',
          not (_APP / 'music-dl-sidecar.exe').exists()
          and not (_APP / 'binaries').exists()
          and not list(_APP.rglob('*.exe'))
          and not list(_APP.rglob('*.go'))
          and not (_APP / 'go.mod').exists())
    check('E10 L1 模块注释声明进程内装配、StdCommandRunner 只留独立 CLI 形态',
          '生产装配不再 `Command::new`' in l1mod
          and '只保留给独立 CLI 部署形态' in l1mod
          and 'pub mod rust_sidecar_runner;' in l1mod)

    # ---- T tooltip 裁剪（字体显示不全） ----
    css_rules = re.sub(r'/\*[\s\S]*?\*/', '', css)
    check('T1 CSS 不再用 ::after 伪元素做 tooltip（仅允许无 content 的材质反射覆盖）',
          '.sg-ico-btn::after' not in css_rules and 'content:attr(data-tip)' not in css_rules
          and not __import__('re').search(r'::after\s*\{[^}]*content:(?!"")[^;}]+', css_rules))
    check('T2 body 层 fixed 浮层，不受 .sg-card overflow:hidden 裁剪',
          '.sg-ico-tip{' in css and 'position:fixed' in css
          and "document.body.appendChild(tip)" in js and "'sgIcoTip'" in js)
    check('T3 tooltip 关联与关闭：role/aria-describedby/Esc/focusin/pointerover',
          all(x in js for x in ("'role', 'tooltip'", "'aria-describedby', 'sgIcoTip'",
                                "e.key === 'Escape'", 'focusin', 'pointerover')))
    check('T4 title 运行时移除、helper 不重写 title，避免原生双份提示',
          "removeAttribute('title')" in js and "removeAttribute('title')" in pjs
          and "el.setAttribute('title', text)" not in js and "el.setAttribute('title', text)" not in pjs)
    check('T5 forced-colors / reduced-motion 覆盖新浮层',
          '.sg-ico-tip' in css.split('@media (prefers-reduced-motion')[1]
          and '.sg-ico-tip' in css.split('@media (forced-colors')[1])
    check('T6 启动时初始化 tooltip', "initIconTooltips();" in js)

    # ---- R 图2 文字还原 ----
    check('R1 两个文件夹按钮还原为文字',
          '<button class="sg-btn sg-btn-sm" id="btnOpenOut" type="button">打开保存目录</button>' in h
          and '<button class="sg-btn sg-btn-sm" id="btnBrowse" type="button">浏览</button>' in h)
    check('R2 ico-folder symbol 与映射表两行已删',
          'id="ico-folder"' not in h and 'href="#ico-folder"' not in h and 'btnOpenOut\t' not in read('docs/icon-button-map.txt')
          and 'btnBrowse\t' not in read('docs/icon-button-map.txt'))
    check('R3 映射表 59 行、图形按钮 59 个、symbol 38 个',
          len(read('docs/icon-button-map.txt').strip().split('\n')) == 59
          and len(re.findall(r'<button\b[^>]*class="[^"]*\bsg-ico-btn\b', h)) == 59
          and len(re.findall(r'<symbol id="ico-', h)) == 38)

    # ---- Q 音质补齐 ----
    check('Q1 后端新增 sidecar_qualities 命令并注册',
          'pub fn sidecar_qualities(' in cmd and 'sidecar_qualities,' in lib
          and '#[tauri::command]\npub fn sidecar_qualities' in cmd)
    check('Q2 档位只做查表归一、不联网探测账号权益',
          '不联网' in cmd and 'fn sidecar_quality_option' in cmd
          and '"--available"' not in cmd.split('pub fn sidecar_qualities')[1].split('/// 多源 Cookie')[0])
    check('Q3 只取实际返回字段，取不到跳过，不伪造档位键',
          'let obj = v.as_object()?;' in cmd and 'if value.is_empty()' in cmd
          and 'unwrap_or_else(|| value.clone())' in cmd)
    check('Q4 码率区第三组结构齐全',
          all(x in h for x in ('foldSidecarQuality', 'sidecarQualityCur', 'sidecarQualityGrid',
                               'sidecarQualityNote', '多源音质', '自动回退')))
    # 同步并加强：早期实现把 seen 的 value 存成字符串再 `{...o}` 展开，label/format/bitrate
    # 全丢，非 auto 档渲染成空白按钮。断言新实现的「Map 存对象 + 逐字段并集」与反向回归守卫。
    check('Q5 前端按对象逐字段取并集渲染、无档位时如实降级、不写死档位键',
          all(x in js for x in ("invoke('sidecar_qualities')", 'const seen = new Map()',
                                "value: 'auto', label: '自动回退（音源阶梯选择）'",
                                "if (!v || v === 'auto') return",
                                'entry = { value: v, label, format, bitrate, labels: [] }',
                                'seen.set(v, entry)', 'Array.from(seen.values())',
                                '档位键取自', '悬停可见各源叫法',
                                '档位表暂不可用，保持自动回退'))
          and 'Array.from(seen, ([value, o]) => ({ value, ...o }))' not in js)
    check('Q6 动态渲染后可重新绑定且不叠加监听',
          "bindQualityGroup('sidecarQualityGrid', 'sidecarQualityCur', 'sg_sidecar_quality', '多源', null)" in js
          and 'grid.onclick = e => {' in js and 'grid.addEventListener(\'click\'' not in js)
    check('Q7 doStart 把选中档位传进 sidecar_quality（auto/空回落 null）',
          "sidecarQualityRaw !== 'auto' ? sidecarQualityRaw : null" in js
          and 'sidecarQuality, durMin' in js
          and 'pub sidecar_quality: Option<String>' in cmd)
    check('Q8 后端透传 format 与 bitrate，不伪造缺失字段',
          'pub format: Option<String>' in cmd and 'pub bitrate: Option<u64>' in cmd
          and '["format", "Format"]' in cmd and '["bitrate", "Bitrate"]' in cmd
          and '.filter(|n| *n > 0)' in cmd)
    check('Q9 多源音质按钮按既有口径显示码率与文件格式',
          'function formatSidecarQualityLabel(o)' in js
          and "formatSidecarQualityLabel(o)" in js
          and "'-' + fmt.toUpperCase() + '-' + fmt" in js
          and "Math.round(kbps) + 'k'" in js)

    # ---- C 全局一致性（以 7 源版最新事实为准） ----
    m = re.search(r'generate_handler!\[([\s\S]*?)\]\)', lib)
    handlers = re.findall(r'\b(\w+)\b', m.group(1))
    defined = set(re.findall(r'pub (?:async )?fn (\w+)\s*\(', cmd)) | set(
        re.findall(r'pub (?:async )?fn (\w+)\s*\(', read('src-tauri/src/l5/music_commands.rs'))) | set(
        re.findall(r'pub (?:async )?fn (\w+)\s*\(', read('src-tauri/src/l5/desktop_commands.rs')))
    check('C1 96 条注册与定义双向一致、无重复',
          len(handlers) == 96 and len(set(handlers)) == 96
          and not (set(handlers) - defined), str(set(handlers) - defined))
    check('C2 前端 invoke 名全部已注册',
          not (set(re.findall(r"(?:rawInvoke|invoke)\(\s*['\"]([\w]+)['\"]", js + pjs)) - set(handlers)))
    check('C3 事实源仍是 7 源 / 5 sidecar / 5 扫码',
          'pub const SOURCES: [SourceInfo; 7]' in catalog
          and 'pub const SIDECAR_SEARCH_SOURCES: [&str; 5]' in catalog
          and 'pub const QR_SOURCES: [&str; 5]' in catalog)
    check('C4 文档如实标注列得出名字≠真能搜到', '空壳' in cap and '接口有' in cap)
    check('C5 双许可全文仍在',
          (_APP / 'LICENSE-UPSTREAM-AGPL-3.0.txt').is_file()
          and (_APP / 'LICENSE-UPSTREAM-MIT.txt').is_file())

    # ---- U 四材质×明暗检验后的 UI 修复 ----
    style = read('src/style.css')
    check('U1 「听歌」两字已去掉，副文本仍在听歌页顶栏框内',
          '<h1>听歌</h1>' not in h and '在线播放器 · 由本机 WebView 输出音频' in h
          and h.index('class="sg-top sg-pl-top"') < h.index('在线播放器 · 由本机 WebView 输出音频') < h.index('</header>', h.index('class="sg-top sg-pl-top"')))
    gen = re.findall(r'([^{}]+)\{([^{}]*)\}', style)
    brand = [r for r in gen if '.sg-brand>div:last-child' in r[0]]
    check('U2 生成产物 style.css 未手改，独立层覆盖品牌区锁高',
          len(brand) == 1 and 'height:42px' in brand[0][1]
          and '.sg-brand>div:last-child{height:auto;min-height:42px}' in css
          and css.index('.sg-brand>div:last-child') < css.index('.sg-sr{'))
    check('U3 返回按钮图标语义修正为左箭头',
          'id="btnBackDownload"' in h and '#ico-back' in h and 'ico-download' not in h
          and 'btnBackDownload\tback\t' in read('docs/icon-button-map.txt'))
    check('U4 38 个 symbol 全部定义、无近似重复的 download',
          len(re.findall(r'<symbol id="ico-', h)) == 38
          and not (set(re.findall(r'<use href="#ico-([\w-]+)"', h)) - set(re.findall(r'<symbol id="ico-([\w-]+)"', h))))
    check('U5 检验报告覆盖 4 材质 × 明暗 8 组与三类检验维度',
          all(x in read('docs/UI检验报告_四材质明暗.md') for x in
              ('磨砂玻璃', '液态玻璃', '云母 MICA', '棱光 · Rimlit', '达标', '重复的图案', '是否符合逻辑', '信息不足')))

    # ---- S 本地播放器提速（低风险落地项） ----
    proxy = read('src-tauri/src/l1/stream_proxy.rs')
    check('S1 回环代理复用进程级 ureq Agent 连接池',
          'static AGENT: OnceLock<ureq::Agent>' in proxy and 'fn agent() -> ureq::Agent' in proxy
          and 'let agent = agent();' in proxy and 'AgentBuilder::new()' in proxy
          and proxy.count('let agent = ureq::AgentBuilder') == 0)
    check('S2 下一首直链后台预取：不 await、不改状态、有去重与上限',
          all(x in pjs for x in ('function prefetchNext(', 'prefetching = new Set()',
                                  'state.resolved.size > 64', 'prefetchNext(track);',
                                  '.catch(() => {}).finally(')))
    check('S3 提速研究文档列权威依据与信息不足',
          all(x in read('docs/本地播放器提速研究.md') for x in
              ('ureq 2.12.1', 'web.dev', 'Microsoft Learn', 'MDN', 'Range', '未实机测速')))

    # ---- V 两轮交叉裁决后修复的固化断言 ----
    proxy = read('src-tauri/src/l1/stream_proxy.rs')
    embed = read('src-tauri/src/l1/embedded_sidecar.rs')
    library = read('src-tauri/src/l0/library.rs')
    main_js = read('src/main.js')
    html = read('src/index.html')
    conf = json.loads(read('src-tauri/tauri.conf.json'))
    check('V1 请求头超时/不完整一律拒绝，serve 回 408',
          all(x in proxy for x in ('ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock',
                                   'HTTP 请求头不完整', '408, "Request Timeout"'))
          and 'Ok(0) | Err(_) => break' not in proxy.split('fn read_head')[1].split('fn header_value')[0])
    check('V2 每连接一线程有 AtomicUsize 上限且配对回收',
          all(x in proxy for x in ('const MAX_CONNS: usize = 32', 'static LIVE: AtomicUsize',
                                   'LIVE.fetch_add(1, Ordering::SeqCst)', 'LIVE.fetch_sub(1, Ordering::SeqCst)')))
    runner = read('src-tauri/src/l1/rust_sidecar_runner.rs')
    cli = read('music-dl-sidecar-rs/src/cli.rs')
    providers = read('music-dl-sidecar-rs/src/providers.rs')
    check('V3 进程内 runner 复用真实 CLI 分发，产出同一 ProcessOutcome',
          'music_dl_sidecar_rs::cli::run_in_process' in runner
          and 'pub fn run_in_process(' in cli
          and 'ProcessOutcome::new(out.stdout, out.stderr, out.exit)' in runner
          and 'impl CommandRunner for InProcessRunner' in runner)
    check('V4 端点未配置如实返回失败口径，不伪造数据',
          '端点未配置' in providers and 'ENDPOINTS_JSON' in providers
          and 'generic/3' in runner and '不伪造' in providers)
    check('V5 超时与诊断如实：status_text 返回 String 且无假超时',
          'pub fn status_text() -> String' in embed
          and 'crate::l1::embedded_sidecar::status_text()' in lib
          and '无等价替代' in runner and 'let _ = (program, timeout_ms);' in runner)
    check('V6 托盘取空留痕 + bundle.icon 补 png',
          '托盘将使用系统默认图标' in lib and conf['bundle']['icon'] == ['icons/icon.ico', 'icons/icon.png']
          and (_APP / 'src-tauri/icons/icon.png').is_file())
    check('V7 Shuffle 上一首按 shuffle_order 环形回退，与 next 对称',
          '(pos + len - 1) % len' in library and '(pos + 1) % self.shuffle_order.len()' in library
          and 'fn previous_track' in library)
    check('V8 三个收起按钮可访问名带区域名且 bindFold 同步',
          all(f'aria-label="收起{z}"' in html for z in ('歌单区', '设置区', '结果区'))
          and "function bindFold(btnId, bodyId, cardId, zoneName)" in main_js
          and "(folded ? '展开' : '收起') + (zoneName || '')" in main_js)
    check('V9 CONTRACT.md 23/24 口径澄清',
          '23 个 stdio 命令（另有 1 个 `search-server`' in json.loads(read('fixtures/go_baseline.json'))['files']['docs/CONTRACT.md'])
    _release = read('docs/交付校验.md')
    check('V10 放行页如实标注纯源码 + 原生内嵌代次，不伪造成品',
          '纯源码包' in _release
          and '不含任何 `.exe`' in _release
          and '原生内嵌' in _release
          and 'src-tauri/binaries/' in _release
          and 'include_bytes!' in _release
          and '96 条' in _release
          and 'cargo build --release' in _release
          and '不要拿任何随目录散落的旧 exe 当本代次成品' in _release
          # 旧代次的自我指涉警示与「已删 exe 仍是编译期输入」口径不得回潮
          and '*包内 `songgrab.exe` 不是当前源码的构建产物' not in _release
          and '全量共 72 条命令' not in _release
          and 'zip 内唯一的 `.exe` 是' not in _release
          and '编译期输入 / 释放比对物' not in _release)
    check('V11 裁决报告列明 5 类误报与 8 项修复',
          all(x in read('docs/两轮交叉裁决与修复报告.md') for x in
              ('剔除的误报', '最后确认的 bug', '社区依据', '信息不足')))

    print('-' * 60)
    if FAILS:
        print('失败 %d 项：%s' % (len(FAILS), ', '.join(FAILS)))
        return 1
    print('全部通过（%d 项交叉静态断言）' % len(PASS))
    return 0


if __name__ == '__main__':
    sys.exit(main())
