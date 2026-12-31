#!/usr/bin/env python3
"""Rust 重写等价性静态断言（不编译 Rust/Go，只核对源码与契约的一致性）。

事实源：冻结的 Go 行为基线 `fixtures/go_baseline.json`（原 `music-dl-sidecar/` 21 个文本条目
逐字冻结，含共享码表 `internal/contract/exit_codes.json`）；被检对象：`music-dl-sidecar-rs/` 与
`src-tauri/src/l1/` 的调用侧接线。覆盖：24 命令、退出码/错误分类、7 源/5 QR、
能力位差异、音质阶梯、7 源链接规则（正则/canonical/证据/提示）、search-server
契约、cookie 口径，以及生产侧接线不误接尚未实现的内容层（Rust 进程内逻辑与生产多源引擎解耦）。
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = json.loads((ROOT / "fixtures/go_baseline.json").read_text(encoding="utf-8"))


def gtext(rel: str) -> str:
    """Golden Master 冻结的 Go 文本；与旧版目录读取返回逐字相同的字符串。"""
    return FIXTURE["files"][rel]
RS = ROOT / "music-dl-sidecar-rs"
TAURI = ROOT / "src-tauri"
ok = fail = 0


def chk(name, cond, detail=""):
    global ok, fail
    if cond:
        ok += 1
        print(f"PASS {name}")
    else:
        fail += 1
        print(f"FAIL {name} {detail}")


def read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def go_str(lit: str) -> str:
    """解码 Go/Rust 双引号字符串字面量；未知转义（如正则 \w）按字面保留。"""
    try:
        return json.loads('"' + lit + '"')
    except (ValueError, json.JSONDecodeError):
        return lit.encode("utf-8").decode("unicode_escape")


def quoted_strings(text: str) -> list:
    return [go_str(m) for m in re.findall(r'"((?:[^"\\]|\\.)*)"', text)]


# ---------------------------------------------------------------- 1 命令清单
cmd_go = gtext("cmd/music-dl-sidecar/commands.go")
cmd_rs = read(RS / "src/commands.rs")
go_cmds = re.findall(r'"([a-z-]+)"', re.search(r"var commands = \[\]string\{([\s\S]*?)\}", cmd_go).group(1))
rs_cmds = re.findall(r'"([a-z-]+)"', re.search(r"pub const COMMANDS: \[&str; 24\] = \[([\s\S]*?)\];", cmd_rs).group(1))
chk("Q1 24 个命令逐项同序", len(go_cmds) == 24 and go_cmds == rs_cmds, f"go={go_cmds} rs={rs_cmds}")
case_go = re.findall(r'^\s*case ([^:]+):', cmd_go, re.M)
go_cases = [n for line in case_go for n in re.findall(r'"([a-z-]+)"', line)]
chk("Q2 Rust dispatch 覆盖全部 Go case 分支",
    all(re.search(rf'"(?:{re.escape(c)})"', cmd_rs) for c in set(go_cases)))

# ---------------------------------------------------------------- 2 退出码与分类
table = json.loads(gtext("internal/contract/exit_codes.json"))
expected = {int(c["exit"]): c["code"] for c in table["codes"]}
contract_go = gtext("internal/contract/contract.go")
contract_rs = read(RS / "src/contract.rs")
go_exits = {n: int(v) for n, v in re.findall(r"(Exit\w+)\s*=\s*(\d+)", contract_go)}
rs_exits = {n: int(v) for n, v in re.findall(r"pub const (EXIT_\w+): i32 = (\d+)", contract_rs)}
name_map = {"ExitOK": "EXIT_OK", "ExitUsage": "EXIT_USAGE", "ExitGeneric": "EXIT_GENERIC",
           "ExitQuality": "EXIT_QUALITY", "ExitRestricted": "EXIT_RESTRICTED",
           "ExitUnsupported": "EXIT_UNSUPPORTED"}
chk("Q3 六个退出码常量与共享码表逐码一致",
    all(rs_exits.get(name_map[g]) == v for g, v in go_exits.items()) and len(rs_exits) == 6)
go_codes = {n: v for n, v in re.findall(r'(Code\w+)\s*=\s*"([^"]+)"', contract_go)}
rs_codes = {n: v for n, v in re.findall(r'pub const (CODE_\w+): &str = "([^"]+)"', contract_rs)}
code_map = {"CodeUsage": "CODE_USAGE", "CodeGeneric": "CODE_GENERIC", "CodeQuality": "CODE_QUALITY",
            "CodeRestricted": "CODE_RESTRICTED", "CodeUnsupported": "CODE_UNSUPPORTED"}
chk("Q4 错误 code 常量与 Go 逐字一致",
    all(rs_codes.get(code_map[g]) == v for g, v in go_codes.items()) and len(rs_codes) == 5)
chk("Q5 Classify 关键词口径与 4/5 一致",
    all(x in contract_go for x in ('"quality"', '"unavailable"', '"unsupported"', '"-460"', '"vip"', '"login"', '"copyright"'))
    and all(x in contract_rs for x in ('"quality"', '"unavailable"', '"unsupported"', '"-412"', '"-352"', '"-799"', '"-460"', '"460"', '"vip"', '"login"', '"copyright"'))
    and 'RESTRICTED_BUSINESS_CODES' in contract_rs)
chk("Q6 信封字段与 omitempty 口径一致",
    all(f'json:"{x}"' in contract_go for x in ("ok", "command", "data", "error"))
    and all(x in contract_rs for x in ("pub ok: bool", "pub command: String", "pub data: Value", "pub error: Option<ErrorDetail>", 'skip_serializing_if = "str_is_empty"')))
sep = '"=: ' + '\\' + '"' + "'" + '"'
term = '" ' + r'\t\n\r,;'
chk("Q7 Sanitize 关键词/分隔符/终止符与 Go 一致",
    all(x in contract_go for x in ('"cookie"', '"token"', '"secret"', '"password"'))
    and sep in contract_go and term in contract_go
    and all(x in contract_rs for x in ("KEYS: [&str; 4]", '"cookie"', '"token"', '"secret"', '"password"'))
    and ('b' + sep) in contract_rs and ('b' + term) in contract_rs)

# ---------------------------------------------------------------- 3 注册表 / 能力位
reg_go = gtext("internal/registry/registry.go")
reg_rs = read(RS / "src/registry.rs")
go_sources = re.findall(r'"([a-z_]+)":\s+define\(', reg_go)
rs_sources = re.findall(r'"([a-z_]+)"', re.search(r"pub const SOURCES: \[&str; 7\] = \[([\s\S]*?)\];", reg_rs).group(1))
chk("Q8 7 个音源集合一致", set(go_sources) == set(rs_sources) and len(rs_sources) == 7)
go_qr = {x[0] for x in re.findall(r'"([a-z_]+)":\s+\{(\w+)\.(\w+),\s+(\w+)\.(\w+)\}', reg_go)}
rs_qr = set(re.findall(r'"([a-z_]+)"', re.search(r"pub const QR_SOURCES: \[&str; 5\] = \[([\s\S]*?)\];", reg_rs).group(1)))
chk("Q9 5 组扫码源一致（含 qq_wx）", go_qr == rs_qr and "qq_wx" in rs_qr)
cap_doc = gtext("docs/CONTRACT.md")
chk("Q10 能力差异逐项对齐契约",
    'album | `bilibili`' in cap_doc and 'recommend | `migu`, `joox`, `bilibili`' in cap_doc
    and 'Cap::Album => source != "bilibili"' in reg_rs
    and 'Cap::Recommend => !matches!(source.as_str(), "migu" | "joox" | "bilibili")' in reg_rs)
caps_rs = read(RS / "src/providers.rs")
chk("Q11 capabilities 顺序与 Go 一致",
    all(x in cmd_go for x in ('"search", "parse", "playlist", "lyrics", "download", "quality"',
                              '"album"', '"toplist"', '"hot-songs"', '"recommend"', '"category"', '"user-playlists"'))
    and caps_rs.index('"search", "parse", "playlist", "lyrics", "download", "quality"') < caps_rs.index('caps.push("album")')
    and caps_rs.index('caps.push("user-playlists")') > caps_rs.index('caps.push("category")'))

# ---------------------------------------------------------------- 4 音质阶梯
qual_go = gtext("internal/registry/quality.go")
qual_rs = read(RS / "src/quality.rs")
go_fns = ["ResolveSongAudioQuality", "neteaseAutoFallbackOrder", "preferCompatibleFallbackQualities",
          "AudioQualityFallbackOrder", "resolveWithQualityFallback", "DownloadURLWithQualityFallback",
          "QualityOptionFor"]
def snake(name: str) -> str:
    name = re.sub(r'([A-Z]+)([A-Z][a-z])', r'\1_\2', name)
    return re.sub(r'([a-z\d])([A-Z])', r'\1_\2', name).lower()
chk("Q12 音质阶梯 7 个函数全部移植", all(snake(f) in qual_rs for f in go_fns),
    str([f for f in go_fns if snake(f) not in qual_rs]))
chk("Q13 沉浸式档位与 netease 提示 level 集一致",
    'model.AudioQualityVivid' in qual_go and 'model.AudioQualityAtmos' in qual_go
    and 'AudioQuality::Vivid | AudioQuality::Dolby' in qual_rs
    and all(x in qual_go for x in ('"standard", "higher", "exhigh", "lossless", "hires", "dolby", "vivid", "sky", "jyeffect", "jymaster"'))
    and all(x in qual_rs for x in ('"standard" | "higher" | "exhigh" | "lossless" | "hires" | "dolby" | "vivid"', '"sky" | "jyeffect" | "jymaster"')))
chk("Q14 档位表只经 ChoicesFor/choices_for 查询，不复制定义",
    "ChoicesFor(song.Source)" in qual_go and 'registry.ChoicesFor' not in qual_go
    and 'registry::choices_for' in qual_rs and 'pub fn choices_for' in reg_rs
    and 'quality_table()' in reg_rs)
chk("Q15 档位表覆盖 7 源且字段为 value/label/format/bitrate",
    all(f'"{s}": [' in read(RS / "quality_options.json") for s in go_sources)
    and all(f'"{k}"' in read(RS / "quality_options.json") for k in ("value", "label", "format", "bitrate")))

# ---------------------------------------------------------------- 5 链接规则
rules_go = gtext("internal/linkrules/rules.go")
rules_rs = read(RS / "src/linkrules.rs")
go_patterns = re.findall(r'rx\(`([^`]*)`\)', rules_go)
rs_patterns = re.findall(r'r"([^"]*)"', rules_rs)
share_m = re.search(r'Regex::new\((r#".*"#)\)', rules_rs)
rs_share = share_m.group(1)[3:-2] if share_m else ""
# Go 反引号串里 \' 与 Rust 原始串里 ' 在字符类中语义相同。
go_share = go_patterns[-1].replace("\\'", "'")
chk("Q16 7 源正则模式逐条一致且同序",
    go_patterns[:16] == rs_patterns[:16] and len(go_patterns) == 17 and rs_share == go_share,
    f"go={len(go_patterns)} rs={len(rs_patterns)} share_go={go_share!r} share_rs={rs_share!r}")
go_evidence = [go_str(x) for x in re.findall(r'Evidence:\s*"((?:[^"\\]|\\.)*)"', rules_go)]
go_notes = [go_str(x) for x in re.findall(r'Note:\s*"((?:[^"\\]|\\.)*)"', rules_go)]
rs_literals = quoted_strings(rules_rs)
chk("Q17 Evidence / Note 逐字一致（含能力限制如实标注）",
    all(e in rs_literals for e in go_evidence) and all(n in rs_literals for n in go_notes)
    and len(go_evidence) == 7 and len(go_notes) == 7)
go_hosts = [re.findall(r'"([^"]+)"', h) for h in re.findall(r'HostHints:\s*\[\]string\{([^}]*)\}', rules_go)]
chk("Q18 HostHints 逐源一致",
    all(all(h in rules_rs for h in group) for group in go_hosts) and len(go_hosts) == 7)
go_sources_order = re.findall(r'Source:\s*"([a-z]+)"', rules_go)
rs_rule_order = re.findall(r'rule\("([a-z]+)"', rules_rs)
chk("Q19 规则顺序与 SOURCES 一致", go_sources_order == rs_rule_order,
    f"go={go_sources_order} rs={rs_rule_order}")
chk("Q20 canonical 模板逐条一致",
    all(x in rules_rs for x in ("https://www.bilibili.com/video/", "https://www.bilibili.com/medialist/detail/ml",
                                "https://music.163.com/#/playlist?id=", "https://y.qq.com/n/ryqq/playlist/",
                                "https://www.kugou.com/yy/special/single/", "http://www.kuwo.cn/playlist_detail/",
                                "https://music.migu.cn/v5/#/playlist?playlistId=", "https://www.joox.com/hk/playlist/")))
detect_go = gtext("internal/linkrules/detect.go")
chk("Q21 Detect / bareID / WithSource / DetectAll 语义移植",
    all(x in detect_go for x in ("func Detect(", "func bareID(", "func WithSource(", "func DetectAll(", "bare-id-ambiguous", "域名不在 7 源白名单内"))
    and all(x in rules_rs for x in ("pub fn detect(", "pub fn bare_id(", "pub fn with_source(", "pub fn detect_all(", "bare-id-ambiguous", "域名不在 7 源白名单内")))
chk("Q22 裸 id 源与 joox 长度门禁一致",
    '"migu": true, "joox": true' in rules_go and 'matches!(source, "migu" | "joox")' in rules_rs
    and 'len(m.ID) <= 8' in detect_go and 'm.id.len() <= 8' in rules_rs)

# ---------------------------------------------------------------- 6 search-server
ss_go = gtext("cmd/music-dl-sidecar/search_server.go")
ss_rs = read(RS / "src/search_server.rs")
chk("Q23 search-server 契约串逐项一致",
    all(x in ss_go for x in ("PORT:%d", "missing keyword", "missing sources", "method not allowed",
                             "/search", "Access-Control-Allow-Origin", "application/json; charset=utf-8",
                             "ReadTimeout:  30 * time.Second", "WriteTimeout: 60 * time.Second"))
    and all(x in ss_rs for x in ("PORT:{port}", "missing keyword", "missing sources", "method not allowed",
                                 "/search", "Access-Control-Allow-Origin", "application/json; charset=utf-8",
                                 "Duration::from_secs(30)", "Duration::from_secs(60)")))
chk("Q24 7 字段 song 与响应体键一致",
    all(f'json:"{x}"' in ss_go for x in ("id", "name", "artist", "album", "duration", "source", "cover"))
    and 'json:"extra"' not in ss_go and 'json:"url"' not in ss_go
    and all(f'{x}: String' in ss_rs or f'{x}: i64' in ss_rs for x in ("id", "name", "artist", "album", "duration", "source", "cover"))
    and all(x in ss_rs for x in ('"keyword": keyword', '"sources": sources', '"songs": songs', '"total": total')))
chk("Q25 并发多源、未知源/单源错误静默跳过、排序",
    "sync.WaitGroup" in ss_go and 'strings.Split(sourcesParam, ",")' in ss_go
    and 'split(\',\')' in ss_rs and 'thread::scope' in ss_rs
    and 'sort.Slice(results' in ss_go and 'songs.sort_by' in ss_rs
    and 'let Some(client) = client else { continue }' in ss_rs)

# ---------------------------------------------------------------- 7 cookie / flag / 信封出口
main_go = gtext("cmd/music-dl-sidecar/main.go")
cli_rs = read(RS / "src/cli.rs")
chk("Q26 cookie 只走路径/环境变量、覆盖顺序一致",
    all(x in main_go for x in ('fs.StringVar(&opt.CookieFile, "cookie-file"', "MUSIC_DL_COOKIE_", "json.Unmarshal(raw, &values)"))
    and all(x in cli_rs + read(RS / "src/commands.rs") for x in ("MUSIC_DL_COOKIE_", "CookieStore::load", "parse cookie file")))
chk("Q27 command 必须第一个参数、stdout 一行 JSON、stderr 诊断",
    "flag.NewFlagSet" in main_go and "fs.SetOutput(os.Stderr)" in main_go
    and "json.NewEncoder(os.Stdout).Encode(env)" in contract_go
    and 'escape_html_json(&line)' in contract_rs
    and "break; // flag 在非 flag 参数处停止解析" in cli_rs)
pl_go = gtext("cmd/playlist-link/main.go")
pl_rs = read(RS / "src/bin/playlist_link.rs")
chk("Q28 playlist-link 三命令与输出字段一致",
    all(x in pl_go for x in ("sources", "detect", "parse", "--dedup", "--json", "--text", "--source", "--cookie-file"))
    and all(x in pl_rs for x in ('"sources"', '"detect"', '"parse"', '"--dedup"', '"--json"', '"--text"', '"--source"', '"--cookie-file"'))
    and all(x in pl_rs for x in ("hostHints", "patterns", "evidence", "note", "bareIdAllowed", "results")))

# ---------------------------------------------------------------- 8 调用侧重写
lib_rs = read(TAURI / "src/lib.rs")
adapter_rs = read(TAURI / "src/l1/music_dl_sidecar.rs")
embed_rs = read(TAURI / "src/l1/embedded_sidecar.rs")
# 原生内嵌版：断言“不含某旧标识”时须剥离 // 与 //! 注释，避免把“已删除说明”误判为仍在用
import re as _re
def _strip_rs_comments(s: str) -> str:
    s = _re.sub(r'/\*.*?\*/', '', s, flags=_re.S)      # 块注释
    s = _re.sub(r'(?m)//.*', '', s)                     # 行注释（含 //! ///）
    return s
embed_code = _strip_rs_comments(embed_rs)
runner_code = _strip_rs_comments(read(TAURI / "src/l1/rust_sidecar_runner.rs"))
# 2026-12-29 复核修订：crate 内容层端点默认全空，生产装配保留现行内嵌引擎子进程；
# 进程内调用接口仅保留在独立 crate 内，待上游协议适配补齐后再按 Strangler Fig 切换。
l1mod = read(TAURI / "src/l1/mod.rs")
cargo = read(TAURI / "Cargo.toml")
# --- 口径反转（原生内嵌版）：生产装配改为 Rust 进程内 InProcessRunner，不再起 Go exe 子进程 ---
chk("Q29 生产装配接 Rust 进程内 InProcessRunner，不再起内嵌引擎子进程",
    'MusicDlSidecar<InProcessRunner>' in lib_rs
    and 'use crate::l1::rust_sidecar_runner::InProcessRunner;' in lib_rs
    and 'InProcessRunner::default()' in lib_rs
    and 'StdCommandRunner' not in lib_rs
    and 'crate::l1::embedded_sidecar::ensure_program()' in lib_rs)
chk("Q30 进程内调用接口封装在 crate 内且生产经 InProcessRunner 接线",
    'pub fn run_in_process(' in cli_rs
    and 'run_in_process' in cli_rs
    and 'rust_sidecar_runner' in l1mod)
chk("Q31 内嵌层如实标注 Rust 进程内实现，不释放/不伪装 exe 字节",
    'RUST_IN_PROCESS_PROGRAM' in embed_rs
    and 'rust://music-dl-sidecar-rs' in embed_rs
    and 'ensure_at' not in embed_code
    and 'include_bytes!' not in embed_code
    and 'RELEASE_ERR' not in embed_code
    and 'EMBEDDED_NAME' not in embed_code
    and 'crate::l1::embedded_sidecar::ensure_program()' in lib_rs
    and 'crate::l1::embedded_sidecar::status_text()' in lib_rs)
chk("Q32 主程序 Cargo 静态链入 Rust sidecar crate，无 Go 构建入口",
    'music-dl-sidecar-rs' in cargo
    and 'go_baseline' not in cargo
    and (RS / "Cargo.toml").is_file()
    and not list(RS.rglob("*.go")))
chk("Q39 防回退：不再引用任何预编译 sidecar exe / externalBin / include_bytes 释放",
    'externalBin' not in read(TAURI / "tauri.conf.json")
    and 'music-dl-sidecar-x86_64-pc-windows-msvc.exe' not in embed_code
    and 'include_bytes!' not in runner_code)

# ---------------------------------------------------------------- 9 Rust 源码语法降级检查
rs_files = sorted((RS / "src").rglob("*.rs")) + [
    TAURI / "src/l1/local_library.rs",
    TAURI / "src/l5/desktop_commands.rs",
    TAURI / "src/l6_shortcuts.rs",
    TAURI / "src/lib.rs",
]

def lex(s: str) -> bool:
    """Rust 词法降级检查：跳过注释/字符串/原始串/字符字面量/生命周期，再配对括号。"""
    out, i, n = [], 0, len(s)
    while i < n:
        if s.startswith("//", i):
            j = s.find("\n", i); i = n if j < 0 else j + 1; continue
        if s.startswith("/*", i):
            # Rust 块注释可嵌套。
            depth, j = 1, i + 2
            while j < n and depth:
                if s.startswith("/*", j): depth += 1; j += 2
                elif s.startswith("*/", j): depth -= 1; j += 2
                else: j += 1
            i = n if depth else j
            continue
        # 原始字符串 r"..." / r#"..."# / r##"..."##（多级井号）
        if s[i] == 'r':
            h = 0
            while i + 1 + h < n and s[i + 1 + h] == '#': h += 1
            if i + 1 + h < n and s[i + 1 + h] == '"':
                start = i + 2 + h
                end_tag = '"' + '#' * h
                j = s.find(end_tag, start)
                i = n if j < 0 else j + len(end_tag)
                continue
        # 普通/字节串 "..." / b"..."
        if s[i] == '"' or (s[i] == 'b' and i + 1 < n and s[i + 1] == '"'):
            i += 2 if s[i] == 'b' else 1
            while i < n:
                if s[i] == "\\": i += 2; continue
                if s[i] == '"': i += 1; break
                i += 1
            continue
        # 字节字符 b'x' / 字符字面量 'x' / 生命周期 'a
        if s[i] == "'" or (s[i] == 'b' and i + 1 < n and s[i + 1] == "'"):
            i += 2 if s[i] == 'b' else 1
            if i < n and s[i] == "\\": i += 2
            elif i < n: i += 1
            if i < n and s[i] == "'":
                i += 1  # 字面量闭合
            else:
                while i < n and (s[i].isalnum() or s[i] == "_"): i += 1  # 生命周期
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

chk("Q33 所有 Rust 文件词法括号配对通过（降级检查）", all(lex(read(f)) for f in rs_files))
chk("Q34 所有 Rust 文件都有模块归属（lib/bin/mod 注册齐备）",
    all(x in read(RS / "src/lib.rs") for x in ("pub mod cli;", "pub mod commands;", "pub mod contract;",
                                              "pub mod linkrules;", "pub mod model;", "pub mod providers;",
                                              "pub mod quality;", "pub mod registry;", "pub mod search_server;"))
    and '[[bin]]' in read(RS / "Cargo.toml"))

# ---------------------------------------------------------------- 10 第 1 轮审查修复项
cli_rs = read(RS / "src/cli.rs")
providers_rs = read(RS / "src/providers.rs")
model_rs = read(RS / "src/model.rs")
ss_rs = read(RS / "src/search_server.rs")
embed_rs = read(TAURI / "src/l1/embedded_sidecar.rs")
cargo_rs = read(TAURI / "Cargo.toml")
chk("Q35 Go flag 单横线/双横线等价、bool 严格解析",
    'arg.starts_with(\'-\')' in cli_rs
    and 'let body = arg.strip_prefix("--").unwrap_or_else(|| &arg[1..]);' in cli_rs
    and 'fn parse_go_bool(' in cli_rs
    and '"1" | "t" | "T" | "TRUE" | "true" | "True"' in cli_rs
    and '"0" | "f" | "F" | "FALSE" | "false" | "False"' in cli_rs
    and 'single_dash_flags_match_go_flag_package' in cli_rs)
chk("Q36 序列化失败不输出空行、duration 对齐 Go int、端点表真实生效",
    '"envelope serialization failed"' in contract_rs
    and 'pub duration: i64' in model_rs
    and 'duration: song.duration' in ss_rs
    and 'ENDPOINTS_JSON' in providers_rs and 'endpoints_table().endpoints.get(&key)' in providers_rs
    and 'url_with_params(base, params)' in providers_rs)
chk("Q37 capabilities 运行时能力位与 Go 接口断言一致、坏结构不伪装空结果",
    'fn capabilities_match_go_interface_assertions' in providers_rs
    and 'has_capability(&self.source, Cap::' in providers_rs
    and 'source response has no song array' in providers_rs
    and 'fn bad_shape_is_reported_not_disguised_as_empty_result' in providers_rs)
chk("Q38 search-server keep-alive / header 上限、进程内形态边界、生产接线不误接未实现内容层",
    'MAX_HEADER_BYTES: usize = 1 << 20' in ss_rs
    and 'Connection: {connection}' in ss_rs and 'keep_alive' in ss_rs
    and 'fn response_body_keys_are_sorted_like_go_json_map' in ss_rs
    and 'search-server requires a standalone process' in cli_rs
    and 'music-dl-sidecar-rs' in cargo_rs
    and 'include_bytes!' not in embed_code
    and 'InProcessRunner' not in embed_code
    and 'RELEASE_ERR' not in embed_code)

print("-" * 60)
print(f"合计 {ok} PASS / {fail} FAIL")
sys.exit(1 if fail else 0)
