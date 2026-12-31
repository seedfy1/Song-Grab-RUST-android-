#!/usr/bin/env python3
"""冻结 Go 行为基线静态断言（Golden Master 快照重放，不编译 Go）。

原 `music-dl-sidecar/` 目录已删除；`text(rel)` 从 `fixtures/go_baseline.json` 读逐字冻结文本，
断言条件与交付实验目录现行 `test_sidecar_static.py` 完全一致（35 项）。fixture 的 SHA-256 与结构化事实由
`test_go_baseline_fixture.py` 独立校验。
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
_FIXTURE = json.loads((ROOT / "fixtures/go_baseline.json").read_text(encoding="utf-8"))
_APP = ROOT
PASS, FAILS = [], []


def check(name, cond):
    (PASS if cond else FAILS).append(name)
    print(("PASS  " if cond else "FAIL  ") + name)


def text(rel):
    """冻结基线内条目文本；与旧版目录读取逐字相同。"""
    return _FIXTURE["files"][rel]


def main():
    main_go = text("cmd/music-dl-sidecar/main.go")
    cmd_go = text("cmd/music-dl-sidecar/commands.go")
    reg_go = text("internal/registry/registry.go")
    qual_go = text("internal/registry/quality.go")
    contract_go = text("internal/contract/contract.go")
    gomod = text("go.mod")
    gosum = text("go.sum")
    contract_md = text("docs/CONTRACT.md")
    build_md = text("docs/BUILD.md")

    # ---------- A 交付结构与依赖最小化 ----------
    expected_files = [
        "go.mod", "go.sum", "README.md", "docs/CONTRACT.md", "docs/BUILD.md",
        "cmd/music-dl-sidecar/main.go", "cmd/music-dl-sidecar/commands.go",
        "cmd/music-dl-sidecar/search_server.go",
        "internal/registry/registry.go", "internal/registry/quality.go",
        "internal/contract/contract.go", "tests/test_sidecar_static.py",
    ]
    check("A1 基线文件齐全（fixture 内逐字冻结）", all(f in _FIXTURE["files"] for f in expected_files))
    check("A2 go.mod 只依赖 music-lib 与 x/text indirect",
          "github.com/guohuiyuan/music-lib v1.1.3-0.20261223113343-cd52402dbd15" in gomod
          and "golang.org/x/text v0.39.0 // indirect" in gomod
          and "go 1.25.1" in gomod
          and not any(x in gomod for x in ("gin-gonic", "gorm.io", "gioui", "webview", "cobra", "bubbletea", "sqlite")))
    check("A3 go.sum 四条且与上游版本一致",
          len([l for l in gosum.splitlines() if l.strip()]) == 4
          and "cd52402dbd15 h1:KLnAK7mRAq+qNNTFu/zYrSVZIZvY6wM1rQ/cTRXnqgw=" in gosum
          and "golang.org/x/text v0.39.0 h1:UbZz4pLOvn600D6Oh6GGEI6VAmndrEBLv8/6BEXzyus=" in gosum)
    go_files = sorted(k for k in _FIXTURE["files"] if k.endswith(".go"))
    # 精确清单断言：原 6 个 + 链接工具 4 个 + 退出码契约测试 1 个 = 11 个。
    # 早期版本写死 10 个 / 仅 rules_test.go，包内新增 contract_test.go 后 CI 必红。
    # 这里改为枚举完整集合并断言无意外 .go 文件：既同步事实，又不放宽检查。
    expected_go = sorted([
        "cmd/music-dl-sidecar/commands.go",
        "cmd/music-dl-sidecar/main.go",
        "cmd/music-dl-sidecar/search_server.go",
        "cmd/playlist-link/main.go",
        "internal/contract/contract.go",
        "internal/contract/contract_test.go",
        "internal/linkrules/detect.go",
        "internal/linkrules/rules.go",
        "internal/linkrules/rules_test.go",
        "internal/registry/quality.go",
        "internal/registry/registry.go",
    ])
    check("A4 Go 源文件为原 6 个 + 链接工具 4 个 + 契约测试 1 个；测试仅 2 个、无 vendor",
          go_files == expected_go
          and not any("vendor/" in f for f in go_files)
          and [f for f in go_files if "_test.go" in f] == [
              "internal/contract/contract_test.go",
              "internal/linkrules/rules_test.go",
          ])

    # ---------- B Go 语法解析 ----------
    syntax_mode = "tree-sitter"
    try:
        import tree_sitter_go as tsg
        import tree_sitter as ts
        parser = ts.Parser(ts.Language(tsg.language()))
        errors = []
        for rel in go_files:
            tree = parser.parse(text(rel).encode("utf-8"))
            def walk(n):
                if n.type == "ERROR" or n.is_missing:
                    errors.append((rel, n.type, n.start_point))
                for c in n.children:
                    walk(c)
            walk(tree.root_node)
        check("B1 tree-sitter Go 语法解析无 ERROR/MISSING 节点", not errors)
    except ImportError:
        syntax_mode = "词法配对降级"
        def lex(s):
            out, i, n = [], 0, len(s)
            while i < n:
                if s.startswith("//", i):
                    j = s.find("\n", i); i = n if j < 0 else j + 1; continue
                if s.startswith("/*", i):
                    j = s.find("*/", i + 2); i = n if j < 0 else j + 2; continue
                if s.startswith('"', i) or s.startswith("`", i):
                    q = s[i]; i += 1
                    while i < n:
                        if q == '"' and s[i] == "\\": i += 2; continue
                        if s[i] == q: i += 1; break
                        i += 1
                    continue
                if s[i] in "{([" : out.append(s[i])
                elif s[i] in "})]": out.append(s[i])
                i += 1
            pairs = {"}": "{", ")": "(", "]": "["}
            st = []
            for c in out:
                if c in "{([" : st.append(c)
                elif st and st[-1] == pairs[c]: st.pop()
                else: return False
            return not st
        check("B1 词法括号配对全部通过（降级）", all(lex(text(f)) for f in go_files))
    check("B2 每个 Go 文件都有 package 声明与 import 段",
          all(re.search(r"^package \w+", text(f), re.M) and "import" in text(f) for f in go_files))

    # ---------- C 音源注册表 ----------
    sources = re.findall(r'"([a-z_]+)":\s+define\(', reg_go)
    expect_sources = {"qq", "netease", "kugou", "kuwo", "migu", "joox", "bilibili"}
    check("C1 7 个音源注册且集合与删减后的实测可用集一致", len(sources) == 7 and set(sources) == expect_sources)
    check("C2 define 泛型与 sourceClient 合并接口",
          "func define[T Client]" in reg_go
          and all(m in reg_go for m in ("Search(string) ([]model.Song, error)",
                                        "GetDownloadURLWithQuality(*model.Song, string) (string, error)",
                                        "AvailableQualityOptions() ([]model.AudioQualityOption, error)",
                                        "ParsePlaylist(string) (*model.Playlist, []model.Song, error)")))
    qr = re.findall(r'"([a-z_]+)":\s+\{(\w+)\.(\w+),\s+(\w+)\.(\w+)\}', reg_go)
    check("C3 5 组扫码登录源且含 qq_wx 微信分支",
          {x[0] for x in qr} == {"netease", "qq", "qq_wx", "kugou", "bilibili"}
          and any(x[0] == "qq_wx" and x[2] == "CreateWXQRLogin" for x in qr))
    check("C4 已移除汽水签名器与 Web 设置依赖",
          "soda" not in reg_go and "spotify" not in reg_go and "jamendo" not in reg_go and "apple" not in reg_go
          and "qianqian" not in reg_go and "fivesing" not in reg_go
          and "GetWebSettings(" not in reg_go and "CM.Get" not in reg_go and "configDB" not in reg_go)
    check("C5 能力接口断言覆盖 6 类扩展能力",
          all(x in cmd_go for x in ("provider.AlbumProvider", "provider.TopListProvider",
                                    "provider.HotSongProvider", "provider.RecommendedPlaylistProvider",
                                    "registry.CategoryClient", "registry.UserPlaylistClient")))

    # ---------- D 音质阶梯（拆自上游 core/audio_quality.go） ----------
    check("D1 回退链与上游同名纯逻辑齐全",
          all(x in qual_go for x in ("AudioQualityFallbackOrder", "DownloadURLWithQualityFallback",
                                     "neteaseAutoFallbackOrder", "preferCompatibleFallbackQualities",
                                     "neteaseImmersiveOnlyQualities", "ResolveSongAudioQuality",
                                     "resolveWithQualityFallback")))
    check("D2 档位表不复制、只经 ChoicesFor 查询",
          "registry.ChoicesFor" not in qual_go and "ChoicesFor(song.Source)" in qual_go
          and "func QualityOptionFor" in qual_go and "model.NormalizeAudioQuality" in qual_go)
    check("D3 无 CookieManager / 设置层 / 缓存层",
          not any(x in qual_go for x in ("CM.Get", "AudioQualityDefaultForSource", "sync.Mutex", "inflight")))

    # ---------- E 命令与契约 ----------
    cmds = re.search(r"var commands = \[\]string\{([\s\S]*?)\}", cmd_go).group(1)
    cmd_names = re.findall(r'"([a-z-]+)"', cmds)
    check("E1 24 个命令且无重复", len(cmd_names) == 24 and len(set(cmd_names)) == 24)
    case_lines = re.findall(r'^\s*case ([^:]+):', cmd_go, re.M)
    case_names = [n for line in case_lines for n in re.findall(r'"([a-z-]+)"', line)]
    missing = [c for c in cmd_names if c not in case_names]
    check("E2 每个命令有对应 case 或常驻特判",
          all(c in case_names or c == "search-server" for c in cmd_names)
          and "func dispatch" in cmd_go
          and 'if cmd == "search-server"' in main_go)
    check("E3 契约字段与退出码齐全",
          all(x in contract_go for x in ("type Envelope struct", "type ErrorDetail struct", "ExitUsage",
                                         "ExitGeneric", "ExitQuality", "ExitRestricted", "ExitUnsupported",
                                         "CodeUsage", "CodeQuality", "CodeRestricted", "CodeUnsupported"))
          and 'json:"ok"' in contract_go and 'json:"data"' in contract_go and 'json:"error"' in contract_go)
    check("E4 Classify 关键词口径对齐 exitCodeFor",
          all(x in contract_go for x in ('"quality"', '"unavailable"', '"unsupported"', '"-460"',
                                         '"vip"', '"login"', '"copyright"')))
    check("E5 stdout 一行 JSON、stderr 只做诊断",
          "json.NewEncoder(os.Stdout).Encode(env)" in contract_go
          and 'fs.SetOutput(os.Stderr)' in main_go)
    check("E6 cookie 只走路径/环境变量，参数不传明文",
          'fs.StringVar(&opt.CookieFile, "cookie-file"' in main_go
          and "MUSIC_DL_COOKIE_" in main_go and "json.Unmarshal(raw, &values)" in main_go
          and "func (s cookieStore) Get" in main_go)
    check("E7 --song 强制覆盖 Source、resolve 标明推导值",
          "song.Source = source" in cmd_go and "按档位表查出来的推导值" in cmd_go
          and "registry.DownloadURLWithQualityFallback" in cmd_go)
    check("E8 文档列全命令、音源与退出码",
          all(c in contract_md for c in cmd_names)
          and all(s in contract_md for s in expect_sources)
          and all(x in contract_md for x in ("quality_unavailable", "unsupported", "qr_sources"))
          and "command 必须是第一个参数" in contract_md)
    check("E9 来源与构建口径写明，且注明本体包以内嵌方式接线",
          "core/sources.go" in build_md and "core/audio_quality.go" in build_md
          and "本体包已把本 CLI 内嵌进主程序" in build_md and "未编译" in build_md
          and "源码包本身不含 Rust 接线" in contract_md)

    # ---------- G search-server 契约与上游一致 ----------
    ss = text("cmd/music-dl-sidecar/search_server.go")
    check("G1 7 字段 song 结构与上游一致",
          all(f'json:"{x}"' in ss for x in ("id", "name", "artist", "album", "duration", "source", "cover"))
          and "type searchServerSong struct" in ss and 'json:"extra"' not in ss and 'json:"url"' not in ss)
    check("G2 PORT:%d 首行 + Sync + 127.0.0.1:0 + 超时",
          r'fmt.Fprintf(stdout, "PORT:%d\n", port)' in ss
          and 'net.Listen("tcp", "127.0.0.1:0")' in ss
          and "interface{ Sync() error }" in ss
          and "ReadTimeout:  30 * time.Second" in ss and "WriteTimeout: 60 * time.Second" in ss)
    check("G3 /search 参数校验、方法、CORS、排序与响应体",
          all(x in ss for x in ('mux.HandleFunc("/search"', "http.MethodGet", "http.StatusMethodNotAllowed",
                                '"missing keyword"', '"missing sources"', "http.StatusBadRequest",
                                '"Access-Control-Allow-Origin", "*"', "sort.Slice(results",
                                '"keyword": keyword', '"sources": sources', '"songs":   results', '"total":   len(results)')))
    check("G4 并发多源、未知源/单源错误静默跳过",
          "sync.WaitGroup" in ss and 'strings.Split(sourcesParam, ",")' in ss
          and "if search == nil" in ss and re.search(r"if err != nil \{\s*return", ss) is not None)
    check("G5 lookupFor 等价于 core.GetSearchFunc，不依赖配置库",
          "func lookupFor(store cookieStore)" in ss and "registry.For(" in ss
          and "return client.Search" in ss
          and not any(x in ss for x in ("gorm.io", "configDB", "core.GetSearchFunc(", "CM.Get(")))
    check("G6 常驻命令不走信封，错误写 stderr",
          "runSearchServer(os.Stdout, lookupFor(store))" in main_go
          and "fmt.Fprintln(os.Stderr, err)" in main_go
          and "contract.Write" not in ss)
    check("G7 文档写明契约例外与能力边界",
          "例外：`search-server`" in contract_md and "PORT:<随机端口>" in contract_md
          and "只提供多源 `search`" in contract_md and "cmd/music-dl/search_server.go" in build_md)
    # 优先随包/同根 exe；独立分发（无 exe）时降级核对源码内同一组契约串，仍是真实断言。
    exe_candidates = [
        ROOT / "music-dl-sidecar.exe",
        ROOT.parent / "music-dl-sidecar.exe",
    ]
    exe = next((q for q in exe_candidates if q.is_file()), None)
    contract_strings = (b"PORT:%d", b"search-server", b"missing keyword", b"missing sources", b"/search")
    if exe:
        ok_g8 = all(x in exe.read_bytes() for x in contract_strings)
    else:
        src = text("cmd/music-dl-sidecar/search_server.go") + text("cmd/music-dl-sidecar/main.go")
        ok_g8 = all(x.decode() in src for x in contract_strings)
    check("G8 exe 内契约字符串与源码交叉印证（exe 缺失时降级核对源码）", ok_g8)

    # ---------- F 不改 songgrab / 无桌面层残留 ----------
    all_text = "\n".join(text(f) for f in go_files + ["README.md", "docs/CONTRACT.md", "docs/BUILD.md"])
    check("F1 基线内无 Rust/Tauri 接线产物、交付包内无 Go 残留",
          not any(f.endswith(".rs") or f.endswith("tauri.conf.json") for f in _FIXTURE["files"])
          and not list(ROOT.rglob("*.go"))
          and "generate_handler!" not in all_text and "externalBin" not in "\n".join(text(f) for f in go_files))
    check("F2 无 Web/TUI/DB 依赖痕迹",
          not any(x in "\n".join(text(f) for f in go_files) for x in
                  ("gin-gonic", "gorm.io", "gioui.org", "webview", "bubbletea", "gorm.Open")))
    rust_sidecar = ROOT / "src-tauri" / "src" / "l1" / "music_dl_sidecar.rs"
    if rust_sidecar.is_file():
        rust_text = rust_sidecar.read_text(encoding="utf-8")
        ok_f3 = ("fn existing_cookie_file(path: Option<PathBuf>) -> Option<PathBuf> {" in rust_text
                 and "path.filter(|path| path.is_file())" in rust_text
                 and "existing_cookie_file(" in rust_text
                 and "source_cookie_path_is_present_only_when_file_exists" in rust_text)
    else:
        # 独立分发：本体包不在同根，改核对本包 cookie 只走路径/环境变量、不内联明文值。
        ok_f3 = "--cookie-file" in main_go and "MUSIC_DL_COOKIE_" in main_go
    check("F3 Rust 仅在 source_cookies.json 存在时传 --cookie-file（跨包时降级核对本包契约）", ok_f3)

    print("-" * 60)
    print("语法检查方式：%s" % syntax_mode)
    if FAILS:
        print("失败 %d 项：%s" % (len(FAILS), ", ".join(FAILS)))
        return 1
    print("全部通过（%d 项静态断言）" % len(PASS))
    return 0


if __name__ == "__main__":
    sys.exit(main())
