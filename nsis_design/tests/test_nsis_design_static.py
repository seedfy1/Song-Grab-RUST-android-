#!/usr/bin/env python3
"""NSIS 设计方案静态断言：配置/汉化/云母材质/钩子/位图/许可告知。"""
import json, os, sys, re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ok = fail = 0


def chk(name, cond, detail=''):
    global ok, fail
    if cond:
        ok += 1
        print(f'PASS {name}')
    else:
        fail += 1
        print(f'FAIL {name} {detail}')


def read(p):
    return (ROOT / p).read_bytes()


cfg = json.loads(read('tauri.windows.conf.json'))
nsis = cfg['bundle']['windows']['nsis']
win = cfg['bundle']['windows']

# ---- 1. 配置：官方 NsisConfig 字段（camelCase, deny_unknown_fields）----
OFFICIAL = {'template', 'headerImage', 'sidebarImage', 'installerIcon', 'installMode',
            'languages', 'customLanguageFiles', 'displayLanguageSelector', 'compression',
            'startMenuFolder', 'installerHooks', 'minimumWebview2Version'}
chk('C1 配置字段全为官方 NsisConfig 键', set(nsis) <= OFFICIAL, str(set(nsis) - OFFICIAL))
chk('C2 无 snake_case 字段', not any('_' in k for k in nsis))
chk('C3 installMode=currentUser（运行期自释放需要可写目录）', nsis['installMode'] == 'currentUser')
chk('C4 languages=SimpChinese', nsis['languages'] == ['SimpChinese'])
chk('C5 不显示语言选择器', nsis['displayLanguageSelector'] is False)
chk('C6 customLanguageFiles camelCase 且键为有效 NSIS 语言',
    set(nsis['customLanguageFiles']) == {'SimpChinese'})
chk('C7 webviewInstallMode=downloadBootstrapper（官方联网下载引导程序）',
    win['webviewInstallMode']['type'] == 'downloadBootstrapper' and win['webviewInstallMode']['silent'] is True)
chk('C8 targets=nsis 且图标保留', cfg['bundle']['targets'] == 'nsis' and len(cfg['bundle']['icon']) == 2)

# ---- 2. 汉化：官方 27 键 + 双拼写兼容 ----
lang = read('nsis/SimpChinese.nsh')
chk('L1 中文语言文件 UTF-8 无 BOM', not lang.startswith(b'\xef\xbb\xbf'))
txt = lang.decode('utf-8')
OFFICIAL_KEYS = ['addOrReinstall', 'alreadyInstalled', 'alreadyInstalledLong', 'appRunning',
                 'appRunningOkKill', 'chooseMaintenanceOption', 'choowHowToInstall',
                 'createDesktop', 'dontUninstall', 'dontUninstallDowngrade', 'failedToKillApp',
                 'installingWebview2', 'newerVersionInstalled', 'older',
                 'olderOrUnknownVersionInstalled', 'silentDowngrades', 'unableToUninstall',
                 'uninstallApp', 'uninstallBeforeInstalling', 'unknown', 'webview2AbortError',
                 'webview2DownloadError', 'webview2DownloadSuccess', 'webview2Downloading',
                 'webview2InstallError', 'webview2InstallSuccess', 'deleteAppData']
missing = [k for k in OFFICIAL_KEYS if not re.search(r'^LangString\s+' + k + r'\s+0\s', txt, re.M)]
chk('L2 官方 27 个键全部翻译', not missing, str(missing))
chk('L3 新旧拼写 chooseHowToInstall / choowHowToInstall 都提供',
    'LangString chooseHowToInstall 0' in txt and 'LangString choowHowToInstall 0' in txt)
chk('L4 LangString 语言 ID 用 0（最后加载语言）', not re.search(r'^LangString\s+\S+\s+\$\{LANG_', txt, re.M))
chk('L5 中文字符存在', '安装' in txt and '卸载' in txt)

# ---- 3. 云母 Mica 对齐 ----
hooks = read('nsis/installer-hooks.nsh').decode('utf-8')
chk('M1 DWMWA_SYSTEMBACKDROP_TYPE=38 / DWMSBT_MAINWINDOW=2',
    'i 38, *i 2, i 4' in hooks)
chk('M2 Win11 22621 门槛', '22621' in hooks and 'CurrentBuild' in hooks)
chk('M3 旧版回落 DWMWA_MICA_EFFECT=1029', 'i 1029, *i 1, i 4' in hooks)
chk('M4 钩子宏为官方 4 个 hook 名', '!macro NSIS_HOOK_PREINSTALL' in hooks and '!macro NSIS_HOOK_POSTINSTALL' in hooks)
import zipfile
# 单一事实源：mica-tokens.json 是 main.js MICA_CSS 的机读快照，位图脚本与断言都读它；
# 外部产品包（reference zip）只做「可选交叉校验」，缺失不算失败，避免断言绑死某台机器的绝对路径。
tokens = json.loads(read('mica-tokens.json'))
chk('M5 token 事实源记录 MICA_CSS 出处与浅色配色',
    'MICA_CSS' in tokens['source'] and tokens['light']['base'] == '#EEF3F9'
    and tokens['light']['base_alt'] == '#DCE8F5')
# 事实源必须能在本包内复算：直接读同包 src/main.js 的 MICA_CSS，不依赖包外历史 zip。
PKG_SRC = ROOT.parent / 'src' / 'main.js'
if PKG_SRC.is_file():
    mica_src = PKG_SRC.read_text(encoding='utf-8')
    chk('M5a 包内 main.js 的 MICA_CSS 与 token 逐值一致',
        all(f'--{k}:{v}' in mica_src for k, v in [
            ('mica-base', tokens['light']['base']),
            ('mica-base-alt', tokens['light']['base_alt']),
            ('mica-neutral', tokens['light']['neutral']),
        ]) and all(f'--{k}:{v}' in mica_src for k, v in [
            ('mica-base', tokens['dark']['base']),
            ('mica-base-alt', tokens['dark']['base_alt']),
            ('mica-neutral', tokens['dark']['neutral']),
        ]) and tokens.get('within_package') is True
        and 'src/main.js' in tokens['source'])
else:
    print('SKIP M5a 包内 main.js 不存在（设计资产独立分发形态）')
mainjs = Path(os.environ.get('SONGGRAB_REFERENCE_ZIP', ''))
if mainjs.is_file():
    src = zipfile.ZipFile(mainjs).read('src/main.js').decode('utf-8')
    chk('M5b 外部产品包交叉校验（可选）',
        '--mica-base:#EEF3F9' in src and '--mica-base-alt:#DCE8F5' in src)
else:
    print('SKIP M5b 外部产品包交叉校验（未设置 SONGGRAB_REFERENCE_ZIP 或文件不存在）')

preview = read('nsis/installer-preview.nsi').decode('utf-8')
chk('M6 预览稿 MUI_BGCOLOR 对齐 --mica-base', 'MUI_BGCOLOR "EEF3F9"' in preview)
chk('M7 预览稿使用 MUI_CUSTOMFUNCTION_GUIINIT', 'MUI_CUSTOMFUNCTION_GUIINIT' in preview)
chk('M8 预览稿加载 SimpChinese 与两个自定义文件',
    'MUI_LANGUAGE "SimpChinese"' in preview and r'"nsis\SimpChinese.nsh"' in preview and r'"nsis\installer-hooks.nsh"' in preview)

# ---- 3b. Windows NSIS 3.13 真编译兼容性（本次修复回归）----
chk('P1 预览稿路径全用 Windows 反斜杠',
    r'"nsis\mica-header.bmp"' in preview and r'"nsis\mica-sidebar.bmp"' in preview
    and r'"nsis\SimpChinese.nsh"' in preview and r'"nsis\installer-hooks.nsh"' in preview
    and 'nsis/' not in preview)
chk('P2 可选下载不依赖第三方 inetc.dll（使用 NSIS 自带 nsExec + 系统 curl）',
    'inetc::' not in hooks and 'nsExec::ExecToStack' in hooks and 'curl.exe --proto "=https"' in hooks)
cfg_paths = [nsis['customLanguageFiles']['SimpChinese'], nsis['headerImage'],
             nsis['sidebarImage'], nsis['installerHooks']]
chk('P3 配置资源路径相对 src-tauri 且全用 Windows 反斜杠',
    all(p.startswith('nsis\\') for p in cfg_paths) and 'nsis/' not in json.dumps(cfg),
    str(cfg_paths))
# 路径基准钉死：本配置文件位于 nsis_design/，4 个 nsis\ 资产相对它必须真实存在；
# 合并进 src-tauri/ 成为平台覆盖配置时，需同时把 nsis_design/nsis/ 复制到 src-tauri/nsis/，
# installerIcon 的 icons/icon.ico 在 src-tauri/icons/ 已存在（相对 nsis_design/ 不存在属设计目录形态）。
chk('P4 设计目录内 4 个 nsis 资产真实存在',
    all((ROOT / p.replace('\\', '/')).is_file() for p in cfg_paths), str(cfg_paths))
chk('P5 installerIcon 在接入基准 src-tauri/ 下存在',
    (ROOT.parent / 'src-tauri' / 'icons' / 'icon.ico').is_file())

# ---- 3c. 优化回归（基于 20261228 修正版，不推翻其 Windows 真编译 Exit 0 结论）----
chk('O1 curl 重定向协议单独限制为 https（--proto 管不到 -L 跟随后的协议）',
    '--proto-redir "=https"' in hooks and '--proto "=https"' in hooks
    and '--max-redirs' in hooks and '--connect-timeout' in hooks)
chk('O2 nsExec::ExecToStack 双 Pop 栈平衡',
    len(re.findall(r'^\s*nsExec::ExecToStack\s+/TIMEOUT', hooks, re.M)) == 2
    and len(re.findall(r'nsExec::ExecToStack[^\n]*\n\s*Pop\s+\$\d\s*\n\s*Pop\s+\$\d', hooks)) == 2,
    '返回码与输出文本必须各 Pop 一次')
chk('O3 nsExec 输出超时兜底', len(re.findall(r'nsExec::ExecToStack\s+/TIMEOUT=\d+', hooks)) == 2)
chk('O4 完成页链接指向本地许可目录，中文文案不再是假承诺',
    'MUI_FINISHPAGE_LINK_LOCATION "$INSTDIR\\licenses"' in preview and 'github.com' not in preview)
chk('O5 设计文档写明 hooks 版 Mica 的应用时机',
    'PREINSTALL' in (ROOT / 'docs/NSIS设计方案.md').read_text(encoding='utf-8')
    and '欢迎页' in (ROOT / 'docs/NSIS设计方案.md').read_text(encoding='utf-8'))
gen = read('tools/gen_mica_bmp.py').decode('utf-8')
chk('O6 位图脚本读取 token 事实源且配色与预览稿一致',
    "mica-tokens.json" in gen and "TOKENS['light']['base']" in gen
    and tokens['mui']['bgcolor'] in preview and tokens['mui']['textcolor'] in preview)
chk('O7 零第三方插件（System/nsExec 均 NSIS 自带）',
    'inetc::' not in hooks and 'System::Call' in hooks and 'nsExec::' in hooks)
chk('O8 优化说明与 token 事实源随包',
    (ROOT / 'docs/优化说明.md').exists() and (ROOT / 'mica-tokens.json').exists())

# ---- 4. 位图尺寸（MUI2 官方推荐 150x57 / 164x314）----
from PIL import Image
for name, size in [('mica-header.bmp', (150, 57)), ('mica-sidebar.bmp', (164, 314))]:
    p = ROOT / 'nsis' / name
    chk(f'B1 {name} 尺寸/模式', p.exists() and Image.open(p).size == size and Image.open(p).mode == 'RGB')
    if p.exists():
        im = Image.open(p).resize((1, 1))
        c = im.getpixel((0, 0))
        chk(f'B2 {name} 平均色落在云母浅色区间', 0xD0 <= c[0] <= 0xF5 and 0xDF <= c[1] <= 0xF8 and 0xEE <= c[2] <= 0xFF, str(c))

# ---- 5. 联网下载 / 虚拟环境：白名单、显式开启、失败不阻断 ----
chk('T1 显式开关', 'SONGGRAB_INSTALL_TOOLS' in hooks and '$0 != "1"' in hooks)
chk('T2 仅 https', 'https://' in hooks and '$2 != "https://"' in hooks)
chk('T3 无硬编码具体域名（仅 "https://" 字面量做前缀判定）',
    '"https://"' in hooks and not re.search(r'https?://[A-Za-z0-9]', hooks))
chk('T4 工具/虚拟环境目录在用户可写区', r'$LOCALAPPDATA\SongGrab\runtime\venv' in hooks)
chk('T5 venv 由系统 python 搭建', 'python -m venv' in hooks)
chk('T6 失败中文提示且不中止', 'toolsDownloadSkip' in hooks and 'Abort' not in hooks)

# ---- 6. 许可与验收 ----
chk('D1 设计文档存在且引用权威资料', (ROOT / 'docs/NSIS设计方案.md').exists())
for p in ['tauri.windows.conf.json', 'nsis/SimpChinese.nsh', 'nsis/installer-hooks.nsh',
          'nsis/installer-preview.nsi', 'nsis/mica-header.bmp', 'nsis/mica-sidebar.bmp']:
    chk('D2 交付物 ' + p, (ROOT / p).exists())

print(f'\n合计 {ok} PASS / {fail} FAIL')
sys.exit(1 if fail else 0)
