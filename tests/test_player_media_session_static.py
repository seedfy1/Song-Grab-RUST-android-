#!/usr/bin/env python3
"""播放器媒体会话实现质量静态断言（参考 player_protocols_research.md 的边界判定）。

该研究的结论：控制/元数据协议（MPRIS / Media Session / SMTC）不搬运音频样本，
对 PCM 无损是**结构性**的；可改进的是「实现质量」而非换协议。
故本脚本只锁住实现质量与边界，不把任何优化宣称成音质提升。
"""
import re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
js = (ROOT / 'src' / 'player.js').read_text(encoding='utf-8')
contract = (ROOT / 'docs' / 'PLAYER_CONTRACT.md').read_text(encoding='utf-8')
features = (ROOT / 'docs' / 'MUSIC_FEATURES.md').read_text(encoding='utf-8')
note = ROOT / 'docs' / '播放器协议对齐优化说明.md'
ok = fail = 0


def chk(name, cond, detail=''):
    global ok, fail
    if cond:
        ok += 1
        print(f'PASS {name}')
    else:
        fail += 1
        print(f'FAIL {name} {detail}')


# ---- 1. 动作处理器：Media Session 标准动作集 ----
ACTIONS = ['play', 'pause', 'stop', 'previoustrack', 'nexttrack',
           'seekto', 'seekbackward', 'seekforward']
installed = re.findall(r"setActionHandler\('(\w+)'", js)
chk('C1 8 项标准动作逐项注册', set(ACTIONS) <= set(installed), str(sorted(set(installed))))
chk('C2 动作处理器只安装一次（不随状态同步反复注册）',
    'let mediaSessionHandlersInstalled = false' in js
    and 'function installMediaSessionHandlers()' in js
    and 'if (mediaSessionHandlersInstalled' in js
    and 'mediaSessionHandlersInstalled = true' in js)
chk('C3 seekOffset 缺省按规范取 10 秒且不接收负值',
    'seekOffset) > 0' in js and ': 10' in js
    and js.count('mediaSessionSeekTo(') >= 4)

# ---- 2. playbackState 三态与事件同步 ----
chk('C4 playbackState 只取 none/paused/playing',
    "'playing' ? 'playing' : (state.phase === 'paused' ? 'paused' : 'none')" in js
    and 'state.phase === \'ended\'' not in js.split('playbackState =')[1].split(';')[0])
# pause / ended / playing / error 后都要同步，避免系统媒体 UI 停在 playing。
# 限定在 wireAudio() 函数体内：文件其它位置（如封面图片）也有名为 error 的监听器。
wire = js.split('function wireAudio(el)', 1)[1].split('\nfunction ', 1)[0]
for ev in ['playing', 'pause', 'ended', 'error']:
    seg = wire.split(f"addEventListener('{ev}'", 1)
    chk(f'C5 {ev} 事件同步 playbackState', len(seg) == 2 and 'syncBrowserMediaSession()' in seg[1][:700])

# ---- 3. positionState 轻量更新与钳位 ----
chk('C6 独立轻量 positionState 函数', 'function updateMediaSessionPosition()' in js)
chk('C7 position 钳位且 playbackRate 来自 state.rate',
    'Math.max(0, Math.min(dur, audio.currentTime || 0))' in js
    and 'playbackRate: state.rate' in js and 'Number.isFinite(audio.duration)' in js)
for ev in ['timeupdate', 'seeked', 'ratechange', 'durationchange', 'loadedmetadata']:
    seg = js.split(f"addEventListener('{ev}'", 1)
    chk(f'C8 {ev} 更新 positionState', len(seg) == 2 and 'updateMediaSessionPosition()' in seg[1][:400])
chk('C9 positionState 在 1 秒节流分支内（不每帧调用）',
    'state.progressSyncAt >= 1000' in js
    and 'syncPositionToBackend(); updateMediaSessionPosition();' in js)

# ---- 4. 边界：不越界引入协议/音频路径改动 ----
cargo = (ROOT / 'src-tauri' / 'Cargo.toml').read_text(encoding='utf-8')
chk('C10 未新增 D-Bus / SMTC / 音频输出 crate',
    not any(x in cargo.lower() for x in ['zbus', 'dbus', 'windows-media', 'rodio', 'cpal', 'symphonia']))
chk('C11 未注册 D-Bus/MPRIS 服务、未接 WinRT SMTC',
    '尚未注册系统 D-Bus/MPRIS 服务' in js and '未注册 D-Bus' in contract)
chk('C12 仍由 WebView <audio> 输出，控制面不碰音频样本',
    'audio.volume = state.volume' in js and 'audio.src = toPlayableUrl' in js)
chk('C13 音量已绑到实际输出（对应报告 Volume 实现质量分歧）',
    'audio.addEventListener(\'volumechange\'' in js and 'audio.volume = state.volume' in js)

# ---- 5. 文档口径与不虚报音质 ----
chk('C14 契约文档记录 8 项动作与状态/位置同步',
    '8 项标准动作' in contract and 'setPositionState' in contract)
chk('C15 能力表 Media Session 行同步动作集合',
    'seekbackward/seekforward' in features)
chk('C16 优化说明随包且明确「控制协议不影响音质」',
    note.is_file() and '控制协议不影响音质' in note.read_text(encoding='utf-8')
    and '不宣称音质提升' in note.read_text(encoding='utf-8'))
note_text = note.read_text(encoding='utf-8')
# 只检查肯定性宣称；文档中「不宣称音质提升」这类否定句属边界声明，不算虚报。
positive_lines = [l for l in note_text.split('\n')
                  if re.search(r'(音质提升|音质更好|无损提升)', l)
                  and not re.search(r'(不宣称|不把|不存在|不作|不写|无需)', l)]
chk('C17 未把协议优化写成音质改善', not positive_lines, str(positive_lines[:3]))

print(f'\n合计 {ok} PASS / {fail} FAIL')
sys.exit(1 if fail else 0)
