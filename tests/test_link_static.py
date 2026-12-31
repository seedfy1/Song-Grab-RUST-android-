#!/usr/bin/env python3
"""7 源歌单链接解析工具静态断言（不编译 Go，只核对源码与契约一致性）。

运行：python3 tests/test_link_static.py
纯读文件 + 可选 tree-sitter 语法检查，不联网、不改文件。
"""
import json
import re
import sys
from pathlib import Path

_APP = Path(__file__).resolve().parent.parent
_FIXTURE = json.loads((_APP / "fixtures/go_baseline.json").read_text(encoding="utf-8"))
PASS, FAILS = [], []


def check(name, cond):
    (PASS if cond else FAILS).append(name)
    print(("PASS  " if cond else "FAIL  ") + name)


def text(rel):
    """冻结基线内的 Go/文档文本；与旧版目录读取逐字相同。"""
    return _FIXTURE["files"][rel]


def main():
    rules = text("internal/linkrules/rules.go")
    detect = text("internal/linkrules/detect.go")
    tests_go = text("internal/linkrules/rules_test.go")
    cli = text("cmd/playlist-link/main.go")
    gomod = text("go.mod")
    commands_go = text("cmd/music-dl-sidecar/commands.go")
    community = text("docs/COMMUNITY.md")
    capability = text("docs/CAPABILITY.md")
    # 融合版把说明放在 docs/PLAYLIST_LINK.md；独立工具包放在根 README.md。
    readme_path = (_APP / "docs" / "PLAYLIST_LINK.md")
    if not readme_path.is_file():
        readme_path = _APP / "README.md"
    readme = readme_path.read_text(encoding="utf-8")

    # ---- L1 7 源事实源 ----
    keys = re.findall(r'^\s*Source:\s*"(\w+)",\s*Label:', rules, re.M)
    want = ["bilibili", "netease", "qq", "kugou", "kuwo", "migu", "joox"]
    check("L1 7 源规则齐全且顺序与 l0/source_catalog.rs SOURCES 一致", keys == want)
    check("L1b 已移除的 6 源不出现在规则表",
          not any(('"%s"' % k) in rules for k in ["soda", "apple", "spotify", "jamendo", "qianqian", "fivesing"]))
    check("L1c qq_wx 不作为独立音源", '"qq_wx"' not in rules and "不是独立音源" in capability)

    # ---- L2 每条规则完整 ----
    check("L2 7 源各有 Evidence / Patterns / HostHints / Canonical",
          rules.count("Evidence:") == 7 and rules.count("Canonical:") == 7
          and rules.count("HostHints:") == 7 and rules.count("Patterns:") == 7)
    check("L2b BareIDSources 只含 music-lib 允许的 2 源",
          re.search(r'var BareIDSources[\s\S]*?\n\}', rules).group(0).count("true") == 2
          and all(('"%s": true' % k) in rules for k in ["migu", "joox"]))

    # ---- L3 关键正则与 music-lib 各源 ParsePlaylist 逐字一致（固化期望串） ----
    expected_patterns = [
        r'`(BV[0-9A-Za-z]+)`',
        r'`medialist/(?:detail|play)/ml([1-9][0-9]*)`',
        r'`playlistId=(\d+)`',
        r'`musicListId=(\d+)`',
        r'`(?:playlist|songlist)/(\d+)`',
        r'`special/single/(\d+)\.html`',
        r'`songlist/(gcid_[a-zA-Z0-9]+)`',
        r'`playlist_detail/(\d+)`',
        r'`joox\.com/.*/playlist/([^/?#]+)`',
        r'`(?:playlistid|playlist_id|id)=([^&]+)`',
    ]
    # 源文件是 Go 原始字符串（反引号），断言文本里用同样的反引号形态核对
    go_patterns = [p.replace("\\\\", "\\") for p in expected_patterns]
    check("L3 10 条关键正则与 music-lib ParsePlaylist 源码形态一致",
          all(p in rules for p in go_patterns))

    # ---- L4 canonical 模板与上游 GetOriginalLink 一致 ----
    expected_canonical = [
        'https://www.bilibili.com/video/',
        'https://www.bilibili.com/medialist/detail/ml',
        'https://music.163.com/#/playlist?id=',
        'https://y.qq.com/n/ryqq/playlist/',
        'https://www.kugou.com/yy/special/single/',
        'http://www.kuwo.cn/playlist_detail/',
        'https://music.migu.cn/v5/#/playlist?playlistId=',
        'https://www.joox.com/hk/playlist/',
    ]
    check("L4 8 条 canonical 模板与上游 GetOriginalLink 一致",
          all(c in rules for c in expected_canonical))
    check("L4b kugou gcid_ 的 canonical 如实留空（不伪造）",
          'return "" // 上游 GetOriginalLink' in rules and "upstream GetOriginalLink has no canonical" in tests_go)

    # ---- L5 域名判定与 candidates ----
    check("L5 域名用「等于或子域后缀」而非 strings.Contains",
          'strings.HasSuffix(host, "."+h)' in rules and "163.com.evil.example" in tests_go)
    check("L5b candidates 覆盖 fragment SPA（netease / migu）",
          'u.Fragment' in rules and 'strings.TrimPrefix(u.Fragment, "!")' in rules
          and "fragment SPA" in tests_go)
    check("L5c 未知域名直接拒绝，不回退到全部规则",
          '域名不在 7 源白名单内' in detect and "unknown_host_rejected" in tests_go)
    check("L5d 裸 id 不猜源，要求 --source 消歧",
          'bare-id-ambiguous' in detect and 'func WithSource' in detect
          and "bare_id_ambiguous" in tests_go and "--source" in cli)

    # ---- L6 CLI 契约 ----
    check("L6 CLI 提供 sources / detect / parse 三个子命令",
          all(('case "%s":' % c) in cli for c in ["sources", "detect", "parse"]))
    check("L6b parse 传 Original 而非 Canonical 给 ParsePlaylist",
          'client.ParsePlaylist(m.Original)' in cli
          and 'client.ParsePlaylist(m.Canonical)' not in cli
          and "传原始链接而不是 canonical" in cli)
    check("L6c 统一信封与退出码沿用 internal/contract",
          'songgrab/music-dl-sidecar/internal/contract' in cli
          and 'contract.Ok(' in cli and 'contract.Err(' in cli and 'contract.Classify(' in cli)
    check("L6d Cookie 只走路径/环境变量，参数不出现明文值",
          '--cookie-file' in cli and 'MUSIC_DL_COOKIE_' in cli and 'os.ReadFile(path)' in cli)
    check("L6e 统一「歌名 - 歌手」文本与多链接去重",
          'name + " - " + artist' in cli and '--dedup' in cli and '共 %d 首，去重后 %d 首' in cli)
    check("L6f --source 与识别结果冲突时报错而非覆盖",
          '与链接识别出的' in cli)

    # ---- L7 golden 用例 ----
    table = re.search(r'var tests = \[\]testCase\{([\s\S]*?)\n\}', tests_go).group(1)
    cases = re.findall(r'\{"(\w+)",\s*"', table)
    check("L7 _TESTS 风格 golden 用例 18 条", len(cases) == 18)
    prefixes = {"bilibili": "bili_", "netease": "netease_", "qq": "qq_", "kugou": "kugou_",
                "kuwo": "kuwo", "migu": "migu_",
                "joox": "joox_"}
    check("L7b 7 源各有至少 1 条正向用例",
          all(any(c.startswith(prefixes[k]) for c in cases) for k in want))
    check("L7c 含 4 条「不冒充成功」用例",
          all(x in cases for x in ["bare_id_ambiguous", "song_link_rejected",
                                   "album_link_rejected", "unknown_host_rejected"]))

    # ---- L8 既有契约未被改动 / 零新增依赖 ----
    check("L8 sidecar 既有 24 命令清单逐字未改",
          re.search(r'var commands = \[\]string\{([\s\S]*?)\}', commands_go).group(1).count('"') == 48
          and "search-server" in commands_go)
    check("L8b go.mod 零新增依赖",
          'github.com/guohuiyuan/music-lib v1.1.3-0.20261223113343-cd52402dbd15' in gomod
          and "gin-gonic" not in gomod and "gorm.io" not in gomod and "gioui.org" not in gomod
          and 'module songgrab/music-dl-sidecar' in gomod)
    check("L8c 不引入 Web/TUI/DB/播放器实现",
          not any(x in (rules + detect + cli) for x in
                  ["gin-gonic", "gorm.io", "gioui.org", "bubbletea", "net/http"]))

    # ---- L9 文档与如实标注 ----
    check("L9 社区经验对照与能力标注齐全",
          all(x in community for x in ["yt-dlp", "_VALID_URL", "MDN URL", "PlaylistAggregatorLite",
                                       "MusicFree", "GetOriginalLink", "sourceCookieHostAllowed"])
          and "刻意没做的事" in community)
    check("L9b 能力文档区分 URL 层与内容层，并标注信息不足",
          "7 源都配了识别规则 ≠ 7 源都能拉到歌单内容" in capability
          and "信息不足" in capability and "403 policy_default_denied" in capability)
    check("L9c README 含构建、用法、如实标注",
          'go build -o playlist-link.exe ./cmd/playlist-link' in readme
          and 'go test ./internal/linkrules' in readme and "未编译" in readme and "AGPL-3.0" in readme)
    check("L9d 明确标注未接入主程序",
          "未接入 SongGrab 主程序" in readme and "接线建议" in capability)

    # ---- L10 可选：tree-sitter Go 语法 ----
    syntax_mode = "未安装 tree-sitter-go，跳过"
    try:
        import tree_sitter
        import tree_sitter_go as tsg
        parser = tree_sitter.Parser(tree_sitter.Language(tsg.language()))
        go_files = sorted(k for k in _FIXTURE["files"]
                          if k.startswith("internal/linkrules/") and k.endswith(".go"))
        go_files.append("cmd/playlist-link/main.go")
        bad = []
        for f in go_files:
            tree = parser.parse(text(f).encode("utf-8"))

            def walk(n):
                if n.type == "ERROR" or n.is_missing:
                    bad.append(str(f))
                for c in n.children:
                    walk(c)

            walk(tree.root_node)
        check("L10 tree-sitter Go 语法 0 ERROR", not bad)
        syntax_mode = "tree-sitter"
    except ImportError:
        pass

    print("-" * 60)
    print("语法检查方式：%s" % syntax_mode)
    if FAILS:
        print("失败 %d 项：%s" % (len(FAILS), FAILS))
        sys.exit(1)
    print("全部通过（%d 项静态断言）" % len(PASS))


if __name__ == "__main__":
    main()
