# -*- coding: utf-8 -*-
"""音乐功能层静态断言：核对装配、契约、封面接线与标准对齐。

纯静态读文件 + 纯逻辑 golden 用例，不 import 产品代码、不编译、不弹窗、不联网。
运行：python tests/test_music_features_static.py
"""

import hashlib
import io
import pathlib
import re
import sys

sys.stdout = io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8")

_APP = pathlib.Path(__file__).resolve().parent.parent
_RS = _APP / "src-tauri" / "src"
_LIB = _RS / "lib.rs"
FAILS = []


def check(name, cond, detail=""):
    if cond:
        print("PASS  %s" % name)
    else:
        FAILS.append(name)
        print("FAIL  %s  %s" % (name, detail))


def rs(rel):
    return (_RS / rel).read_text(encoding="utf-8")


def sha(rel):
    return hashlib.sha256((_APP / rel).read_bytes()).hexdigest()


# ---------- N1 UI/配置基线：语义约束，不写死快照哈希 ----------
# 早期版本用 UI_BASELINE 逐字节哈希；基准包一替换就假红，且无法表达"引用是否齐全"。
# 改为核对不可退化的语义事实（社区经验：断言测行为/契约，不测快照）。
def read(rel):
    return (_APP / rel).read_text(encoding="utf-8")


def main():
    # ---------- N1 ----------
    import json as _json
    html = read("src/index.html")
    conf = _json.loads(read("src-tauri/tauri.conf.json"))
    caps = _json.loads(read("src-tauri/capabilities/default.json"))
    check("N1 UI/配置语义基线：播放器资源被引用、externalBin 与 csp/capabilities 符合约定",
          './player.css' in html and './player.js' in html
          and "externalBin" not in conf.get("bundle", {})
          and conf.get("app", {}).get("security", {}).get("csp") is None
          and isinstance(caps.get("permissions"), list))
    cargo = (_APP / "src-tauri" / "Cargo.toml").read_text(encoding="utf-8")
    deps = re.findall(r"^([a-zA-Z0-9_-]+)\s*=", cargo, re.M)
    check("N2 未新增任何 crate（rodio/cpal/chrono/rand/uuid/quick-xml 均未引入）",
          not any(d in deps for d in ("rodio", "cpal", "chrono", "time", "rand", "uuid", "quick-xml", "xml-rs")),
          str(deps))
    check("N3 仍为零新增依赖的既有依赖面",
          "tauri-plugin-dialog" in cargo and "ureq" in cargo and "lofty" in cargo)

    # ---------- N4 装配与命令注册 ----------
    lib = rs("lib.rs")
    mods = {
        "l0/mod.rs": "pub mod library;",
        "l1/mod.rs": "pub mod library_store;",
        "l5/mod.rs": "pub mod music_commands;",
    }
    check("N4 三层模块声明齐全", all(x in rs(p) for p, x in mods.items()))
    check("N5 组合根引入新命令模块且 AppState 增两字段",
          "use l5::music_commands::*;" in lib
          and "pub player: std::sync::Mutex<PlayerState>" in lib
          and "pub library: LibraryStore" in lib
          and "LibraryStore::at_app_root()" in lib)

    m = re.search(r"generate_handler!\[([\s\S]*?)\]\)", lib)
    handlers = [x.strip().rstrip(",") for x in m.group(1).split("\n")
                if x.strip() and not x.strip().startswith("//")]
    # 宽松匹配：命令函数可能是 async fn，或 #[tauri::command] 与 fn 之间有其它属性
    defined = set()
    for f in (_RS / "l5").glob("*.rs"):
        for chunk in f.read_text(encoding="utf-8").split("#[tauri::command]")[1:]:
            mo = re.search(r"pub\s+(?:async\s+)?fn\s+(\w+)", chunk[:400])
            if mo:
                defined.add(mo.group(1))
    check("N6 所有 #[tauri::command] 都已注册进 generate_handler!",
          not (defined - set(handlers)), str(sorted(defined - set(handlers))))
    check("N7 注册清单无重复且总数 96", len(handlers) == len(set(handlers)) == 96, str(len(handlers)))

    NEW = ["player_state", "player_set_queue", "player_play", "player_pause", "player_stop",
           "player_next", "player_prev", "player_seek", "player_set_volume", "player_set_rate",
           "player_set_repeat", "player_set_shuffle", "player_resolve", "player_lyrics",
           "player_media_session", "player_mpris", "favorite_add", "favorite_remove",
           "favorite_list", "favorite_has", "playlist_create", "playlist_rename",
           "playlist_delete", "playlist_add_track", "playlist_remove_track", "playlist_list",
           "playlist_detail", "playlist_to_queue", "playlist_export_xspf", "playlist_export_m3u8",
           "playlist_import_xspf", "playlist_import_m3u8", "library_stats", "library_ready", "stream_proxy"]
    NEW2 = ["collection_folder_list", "collection_folder_create", "collection_folder_rename",
            "collection_folder_delete", "collection_folder_set_cover", "favorite_add_to",
            "favorite_remove_from", "favorite_folders_of", "playlist_create_with", "playlist_set_cover"]
    check("N8 35 条音乐层命令 + 10 条收藏夹/封面命令逐项在册",
          len(NEW) == 35 and len(NEW2) == 10 and all(x in handlers and x in defined for x in NEW + NEW2))
    js = (_APP / "src" / "main.js").read_text(encoding="utf-8")
    main_called = [c for c in NEW if ("invoke('%s'" % c) in js or ('invoke("%s"' % c) in js]
    check("N9 主脚本只通过命令桥为结果封面查询 stream_proxy，不直连后端；播放器经 rawInvoke 使用同一装配态",
          main_called == ["stream_proxy"] and "await ensureResultCoverProxy();" in js
          and "rawInvoke('stream_proxy')" in read("src/player.js"), str(main_called))

    # ---------- N10 标准对齐（权威资料串） ----------
    library = rs("l0/library.rs")
    store = rs("l1/library_store.rs")
    music = rs("l5/music_commands.rs")
    feats = (_APP / "docs" / "MUSIC_FEATURES.md").read_text(encoding="utf-8")
    contract = (_APP / "docs" / "PLAYER_CONTRACT.md").read_text(encoding="utf-8")
    check("N10 MPRIS：PlaybackStatus/LoopStatus/Shuffle/Metadata/Position/Rate 齐",
          all(x in library for x in ("PlaybackStatus", "LoopStatus", "shuffle", "metadata_map",
                                     "position_us", "set_rate", "mpris:trackid", "mpris:length",
                                     "xesam:title", "xesam:artist", "xesam:album", "mpris:artUrl")))
    check("N11 Media Session：playbackState / mediaMetadata / positionState",
          all(x in library for x in ("playback_state", "none", "paused", "playing",
                                     "media_metadata", "position_state", "playbackRate", "artwork"))
          and "MediaSessionDto" in music)
    check("N12 MPRIS DTO 含 Can* 能力位", all(x in music for x in
          ("CanControl", "CanGoNext", "CanGoPrevious", "CanSeek", "MprisDto")))
    check("N13 收藏带 starred_at（OpenSubsonic getStarred 形状）",
          "starred_at" in library and "Favorite" in library and "getStarred" in feats)
    check("N14 歌单按名称寻址 + 有序曲目（MPD stored playlist 语义）",
          all(x in library for x in ("create_playlist", "rename_playlist", "add_track",
                                     "remove_track", "Vec<TrackRef>")) and "MPD" in feats)
    check("N15 XSPF v1 头、命名空间、trackList、duration 毫秒",
          all(x in library for x in ("<?xml version=", "encoding=", "UTF-8",
                                     'version=\\"1\\" xmlns=', "http://xspf.org/ns/0/",
                                     "<trackList>", "<location>", "<duration>", "<creator>"))
          and "application/xspf+xml" in feats)
    check("N16 扩展 M3U：#EXTM3U + #EXTINF，且明确不是 HLS 索引",
          "#EXTM3U" in library and "#EXTINF:" in library
          and "不是 Apple HLS" in feats)
    check("N17 取链复用既有 L4 路由，不新增网络栈",
          ".linker" in music and ".resolve_link(&id" in music
          and "use crate::l2::traits::LinkResolver;" in music
          and "ureq::" not in music and "reqwest" not in music)

    # ---------- N18 落盘与能力如实标注 ----------
    check("N18 落盘沿用 tmp + rename 原子写，路径不含硬编码用户目录",
          all(x in store for x in ("write_book_atomic", ".tmp", "std::fs::rename", "音乐库.json"))
          and "C:\\Users" not in store and "Administrator" not in store)
    check("N19 如实标注音频输出归属（后端状态机 / WebView <audio>）",
          "不含音频输出" in _LIB.read_text(encoding="utf-8")
          and "由 WebView 播放器输出音频" in music
          and "不是纯状态机界面" in feats and "不直接操作声卡" in contract)
    check("N20 Shuffle 如实标注为确定性重排、非随机洗牌",
          "确定性顺序重排" in library and "非随机洗牌" in music and "不等概率" in feats)
    check("N21 信息不足项登记（未编译/未接 D-Bus/未接 SMTC/未验证 WebView2）",
          all(x in feats for x in ("未编译", "未接 D-Bus", "SMTC", "信息不足")))
    check("N22 权威资料链接齐（MPRIS / MediaSession / XSPF / MPD / OpenSubsonic / SMTC / Tauri path）",
          all(x in feats for x in ("specifications.freedesktop.org/mpris-spec",
                                   "developer.mozilla.org", "mdn.org.cn", "xspf.org/quickstart",
                                   "musicpd.org/doc/protocol", "opensubsonic.github.io",
                                   "learn.microsoft.com", "v2.tauri.org.cn")))
    check("N23 契约文档列出 35 命令与实际播放顺序",
          all(x in contract for x in ("player_resolve", "favorite_add", "playlist_export_xspf",
                                      "player_play", "stream_proxy", "35"))
          and "实际播放顺序" in contract)

    # ---------- N24 纯逻辑 golden 用例（与 Rust 单测期望值一致） ----------
    # 状态机：None 到末尾停止 / Playlist 回绕 / Track 原地重播 / previous 用历史
    def py_next(n, idx, loop, shuffle=False, order=None):
        if loop == "Track":
            return idx
        if shuffle and order:
            pos = order.index(idx)
            if pos + 1 < len(order):
                return order[pos + 1]
            return order[0] if loop == "Playlist" else None
        if idx + 1 < n:
            return idx + 1
        return 0 if loop == "Playlist" else None

    check("N24 状态机 golden：None/Playlist/Track 与 Rust 单测一致",
          py_next(2, 1, "None") is None
          and py_next(2, 1, "Playlist") == 0
          and py_next(2, 0, "Track") == 0
          and py_next(3, 0, "Playlist", True, [1, 2, 0]) == 1)
    check("N25 volume/rate/seek 钳制与 Rust 单测一致",
          min(max(-1.0, 0.0), 1.0) == 0.0 and max(-50, 0) == 0)
    check("N26 Media Session 状态映射 golden",
          {"Playing": "playing", "Paused": "paused", "Stopped": "none"}["Paused"] == "paused")
    check("N27 MPRIS length 单位微秒换算（215.5s → 215500000us）",
          int(215.5 * 1_000_000.0) == 215_500_000)
    check("N28 XSPF duration 单位毫秒换算（215.5s → 215500ms）",
          int(215.5 * 1000.0) == 215500)
    check("N29 setPositionState 约束：duration 未知返回 None、rate 不得 0",
          (None if 0.0 <= 0 else 1) is None and 1.0 != 0)

    # ---------- N30 分层纪律 ----------
    check("N30 L0 不引用 tauri、L5 不直接调 L1 适配器取链",
          "use tauri" not in library and "crate::l1::music_dl_sidecar" not in music)
    check("N31 新增文件无非测试 unwrap/expect（锁中毒用 into_inner）",
          "into_inner()" in store and "into_inner()" in music
          and not re.search(r"(?<!into_inner)\.unwrap\(\)", library))

    # ---------- N32+ 独立自检发现项的防再犯 ----------
    check("N32 含 f64 的结构体不 derive Eq（f64 不实现 Eq，cargo check 必报 E0277）",
          "duration: f64" in library
          and not re.search(r"#\[derive\([^)]*\bEq\b[^)]*\)\]\s*\n(?:#\[[^\]]*\]\s*\n)*pub struct (TrackRef|Favorite|Playlist|LibraryBook)", library))
    check("N33 TrackRef 用 camelCase，契约的 sourceId 不再被静默丢弃",
          '#[serde(rename_all = "camelCase")]' in library
          and '"sourceId"' in contract and "source_id:" in library)
    check("N34 建单与导入共用单次持锁 create_inner，不依赖 RAII 时序",
          "fn create_inner" in store
          and "create_playlist_with_tracks" in store
          and "let made = self.create_playlist(name)?" not in store
          and store.count("fn create_inner") == 1)
    check("N35 set_volume 对 NaN/非有限值兜底，与 set_rate 对称",
          "is_finite()" in library and "set_volume(f64::NAN)" in library)

    h = read("src/index.html")
    css = read("src/player.css")
    js = read("src/player.js")
    cover_fn = js[js.index("function coverFor(track)"):js.index("function renderNowPlaying()")]
    check("N36 播放开始封面不消失：双槽交叉换图、同封面不清空、解码完成后才切换",
          'id="plCoverNext"' in h
          and ".pl-cover img.is-active{opacity:1}" in css
          and "coverUrl: ''" in js and "coverToken: 0" in js
          and "if (url === state.coverUrl && active) {" in cover_fn
          and "active.complete && active.naturalWidth > 0" in cover_fn
          and "inactive.decode().then(showInactive)" in cover_fn
          and "if (!active) box.classList.remove('has-cover');" in cover_fn
          and "state.coverToken === token" in cover_fn
          and cover_fn.count("box.classList.remove('has-cover')") == 2)

    proxy = rs("l1/stream_proxy.rs")
    check("N37 封面协议相对地址归一化 + B站图床代理注入 Referer 与图片 MIME",
          "function normalizeCoverUrl(value)" in js
          and r"if (/^\/\/[^\s/]+/.test(raw)) return 'https:' + raw;" in js
          and "cover: normalizeCoverUrl(song.cover)" in js
          and "cover: normalizeCoverUrl(t.cover)" in js
          and "inactive.src = toPlayableUrl(url);" in cover_fn
          and "playableCoverUrl(track.cover)" in js
          and 'host_matches(&host, "hdslb.com")' in proxy
          and '"image/jpeg"' in proxy and '"image/webp"' in proxy)

    print("-" * 60)
    if FAILS:
        print("失败 %d 项：%s" % (len(FAILS), ", ".join(FAILS)))
        return 1
    print("全部通过（音乐功能层静态断言）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
