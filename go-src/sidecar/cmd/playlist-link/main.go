// Command playlist-link 是 7 源歌单链接解析工具（独立 CLI，不改动 music-dl-sidecar 既有 24 命令契约）。
//
// 与现有体系的关系：同一 Go module，复用 internal/registry 的客户端与 internal/contract 的信封，
// 新增的 internal/linkrules 只负责「链接 → 音源/ID」的识别与归一化；真正的歌单内容由
// music-lib 的 Client.ParsePlaylist 拉取，与 sidecar 的 playlist-parse 命令走的是同一个实现。
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"strconv"
	"strings"

	"github.com/guohuiyuan/music-lib/model"

	"songgrab/music-dl-sidecar/internal/contract"
	"songgrab/music-dl-sidecar/internal/linkrules"
	"songgrab/music-dl-sidecar/internal/registry"
)

const version = "1.0.0"

type options struct {
	command    string
	args       []string
	asJSON     bool
	dedup      bool
	source     string
	cookieFile string
	cookies    map[string]string
}

func usage() string {
	return `playlist-link ` + version + ` — 7 源歌单链接解析工具

用法：
  playlist-link sources [--json]
  playlist-link detect [--json] <链接或分享文案>...
  playlist-link parse  [--json|--text] [--dedup] [--source KEY]
                       [--cookie-file PATH] <链接或分享文案>...

  detect  纯离线：识别音源 / 类型 / ID / canonical 链接，不发任何网络请求
  parse   识别后调 music-lib 的 ParsePlaylist 拉歌单内容（需网络）
  sources 列出 7 源规则、证据与能力限制

Cookie 只走 --cookie-file 指向的 JSON 或 MUSIC_DL_COOKIE_<SOURCE> 环境变量，
参数里不出现明文值（与 docs/CONTRACT.md 一致）。退出码沿用 sidecar 的 2/3/4/5/6。`
}

func parseArgs(argv []string) (options, *contract.ErrorDetail) {
	o := options{cookies: map[string]string{}}
	if len(argv) < 1 {
		return o, detail(contract.CodeUsage, "missing command (sources/detect/parse)", contract.ExitUsage)
	}
	o.command, argv = argv[0], argv[1:]
	for i := 0; i < len(argv); i++ {
		a := argv[i]
		switch {
		case a == "--json":
			o.asJSON = true
		case a == "--text":
			o.asJSON = false
		case a == "--dedup":
			o.dedup = true
		case a == "--source" || a == "--cookie-file":
			if i+1 >= len(argv) {
				return o, detail(contract.CodeUsage, "missing value for "+a, contract.ExitUsage)
			}
			i++
			if a == "--source" {
				o.source = strings.ToLower(strings.TrimSpace(argv[i]))
			} else {
				o.cookieFile = argv[i]
			}
		case strings.HasPrefix(a, "--"):
			return o, detail(contract.CodeUsage, "unknown flag: "+a, contract.ExitUsage)
		default:
			o.args = append(o.args, a)
		}
	}
	if o.command != "sources" && len(o.args) == 0 {
		return o, detail(contract.CodeUsage, "missing link", contract.ExitUsage)
	}
	if o.command != "sources" && o.command != "detect" && o.command != "parse" {
		return o, detail(contract.CodeUsage, "unknown command: "+o.command, contract.ExitUsage)
	}
	return o, nil
}

func detail(code, message string, exit int) *contract.ErrorDetail {
	return &contract.ErrorDetail{Code: code, Message: message, Exit: exit}
}

func loadCookies(path string) (map[string]string, *contract.ErrorDetail) {
	out := map[string]string{}
	if path != "" {
		raw, err := os.ReadFile(path)
		if err != nil {
			return nil, detail(contract.CodeUsage, "cookie file read failed: "+err.Error(), contract.ExitUsage)
		}
		if err := json.Unmarshal(raw, &out); err != nil {
			return nil, detail(contract.CodeUsage, "cookie file json failed: "+err.Error(), contract.ExitUsage)
		}
	}
	for _, r := range linkrules.Rules {
		key := "MUSIC_DL_COOKIE_" + strings.ToUpper(r.Source)
		if v := os.Getenv(key); v != "" {
			out[r.Source] = v // 环境变量覆盖文件，与 docs/CONTRACT.md 一致
		}
	}
	return out, nil
}

// ---------------------------------------------------------------- sources

type sourceRow struct {
	Source    string   `json:"source"`
	Label     string   `json:"label"`
	HostHints []string `json:"hostHints"`
	Patterns  []string `json:"patterns"`
	Evidence  string   `json:"evidence"`
	Note      string   `json:"note"`
	BareID    bool     `json:"bareIdAllowed"`
}

func sourceRows() []sourceRow {
	rows := make([]sourceRow, 0, len(linkrules.Rules))
	for _, r := range linkrules.Rules {
		pats := make([]string, 0, len(r.Patterns))
		for _, p := range r.Patterns {
			pats = append(pats, p.String())
		}
		rows = append(rows, sourceRow{
			Source: r.Source, Label: r.Label, HostHints: r.HostHints,
			Patterns: pats, Evidence: r.Evidence, Note: r.Note,
			BareID: linkrules.BareIDSources[r.Source],
		})
	}
	return rows
}

func runSources(o options) int {
	if o.asJSON {
		contract.Write(contract.Ok("sources", "", map[string]interface{}{
			"version": version, "count": len(sourceRows()), "sources": sourceRows(),
		}))
		return contract.ExitOK
	}
	fmt.Printf("7 源歌单链接规则（%s）\n", version)
	for _, r := range sourceRows() {
		fmt.Printf("\n%s / %s\n  域名: %s\n  模式:\n", r.Source, r.Label, strings.Join(r.HostHints, ", "))
		for _, p := range r.Patterns {
			fmt.Printf("    %s\n", p)
		}
		fmt.Printf("  裸 id: %s\n  证据: %s\n  限制: %s\n", strconv.FormatBool(r.BareID), r.Evidence, r.Note)
	}
	return contract.ExitOK
}

// ---------------------------------------------------------------- detect

type detectRow struct {
	Input  string           `json:"input"`
	OK     bool             `json:"ok"`
	Match  linkrules.Match  `json:"match,omitempty"`
	Reason string           `json:"reason,omitempty"`
}

func resolve(o options, in string) (linkrules.Match, *contract.ErrorDetail) {
	m, reason := linkrules.Detect(in)
	if m.MatchedBy == "bare-id-ambiguous" && o.source != "" {
		m, reason = linkrules.WithSource(m, o.source)
	}
	if o.source != "" && m.Source != "" && m.Source != o.source {
		return m, detail(contract.CodeUsage,
			fmt.Sprintf("--source %s 与链接识别出的 %s 不一致，请去掉 --source", o.source, m.Source),
			contract.ExitUsage)
	}
	if reason != "" {
		return m, detail(contract.CodeUsage, reason, contract.ExitUsage)
	}
	return m, nil
}

func runDetect(o options) int {
	rows := make([]detectRow, 0, len(o.args))
	firstBad := (*contract.ErrorDetail)(nil)
	for _, in := range o.args {
		m, bad := resolve(o, in)
		row := detectRow{Input: in, OK: bad == nil, Match: m}
		if bad != nil {
			row.Reason = bad.Message
			if firstBad == nil {
				firstBad = bad
			}
		}
		rows = append(rows, row)
	}
	if o.asJSON {
		contract.Write(contract.Ok("detect", "", map[string]interface{}{"results": rows}))
		return contract.ExitOK // 逐条状态在 results 里，不伪造整体成功
	}
	for _, r := range rows {
		if !r.OK {
			fmt.Printf("FAIL  %s → %s\n", r.Input, r.Reason)
			continue
		}
		fmt.Printf("%-10s %-9s id=%-20s canonical=%s\n",
			r.Match.Source, string(r.Match.Kind), r.Match.ID, r.Match.Canonical)
	}
	if firstBad != nil {
		return firstBad.Exit
	}
	return contract.ExitOK
}

// ---------------------------------------------------------------- parse

type parsedRow struct {
	Input    string           `json:"input"`
	OK       bool             `json:"ok"`
	Match    linkrules.Match  `json:"match,omitempty"`
	Playlist *model.Playlist  `json:"playlist,omitempty"`
	Songs    []model.Song     `json:"songs,omitempty"`
	Reason   string           `json:"reason,omitempty"`
}

func songLine(s model.Song) string {
	name := strings.TrimSpace(s.Name)
	artist := strings.TrimSpace(s.Artist)
	if artist == "" {
		return name
	}
	return name + " - " + artist
}

func runParse(o options) int {
	cookies, bad := loadCookies(o.cookieFile)
	if bad != nil {
		return emitErr("parse", bad)
	}
	rows := make([]parsedRow, 0, len(o.args))
	firstBad := (*contract.ErrorDetail)(nil)
	for _, in := range o.args {
		m, err := resolve(o, in)
		row := parsedRow{Input: in, Match: m}
		if err != nil {
			row.Reason = err.Message
			if firstBad == nil {
				firstBad = err
			}
			rows = append(rows, row)
			continue
		}
		client, ok := registry.For(m.Source, cookies[m.Source])
		if !ok {
			row.Reason = "音源客户端不可用：" + m.Source
			if firstBad == nil {
				firstBad = detail(contract.CodeUnsupported, row.Reason, contract.ExitUnsupported)
			}
			rows = append(rows, row)
			continue
		}
		// 关键：传原始链接而不是 canonical。music-lib 各源 ParsePlaylist 在自己的正则上匹配，
		// 把自造的 canonical 硬塞进去可能不被其模式接受（yt-dlp 也是把原 URL 交给对应 IE）。
		pl, songs, callErr := client.ParsePlaylist(m.Original)
		if callErr != nil {
			code, exit := contract.Classify(callErr)
			row.Reason = callErr.Error()
			if firstBad == nil {
				firstBad = detail(code, callErr.Error(), exit)
			}
			rows = append(rows, row)
			continue
		}
		row.OK, row.Playlist = true, pl
		row.Songs = append([]model.Song{}, songs...)
		rows = append(rows, row)
	}

	if o.asJSON {
		contract.Write(contract.Ok("parse", "", map[string]interface{}{"results": rows}))
		return contract.ExitOK
	}
	seen := map[string]bool{}
	total, unique := 0, 0
	for _, r := range rows {
		if !r.OK {
			fmt.Fprintf(os.Stderr, "FAIL  %s → %s\n", r.Input, r.Reason)
			continue
		}
		for _, s := range r.Songs {
			total++
			key := strings.ToLower(strings.TrimSpace(s.Name)) + "|" + strings.ToLower(strings.TrimSpace(s.Artist))
			if o.dedup && seen[key] {
				continue
			}
			seen[key] = true
			unique++
			fmt.Println(songLine(s))
		}
	}
	if o.dedup {
		fmt.Fprintf(os.Stderr, "共 %d 首，去重后 %d 首\n", total, unique)
	}
	if firstBad != nil {
		return firstBad.Exit
	}
	return contract.ExitOK
}

func emitErr(command string, d *contract.ErrorDetail) int {
	contract.Write(contract.Err(command, "", d.Code, d.Message, d.Exit))
	return d.Exit
}

func main() {
	o, bad := parseArgs(os.Args[1:])
	if bad != nil {
		fmt.Fprintln(os.Stderr, usage())
		os.Exit(emitErr("playlist-link", bad))
	}
	switch o.command {
	case "sources":
		os.Exit(runSources(o))
	case "detect":
		os.Exit(runDetect(o))
	case "parse":
		os.Exit(runParse(o))
	}
	// 不会到这里：parseArgs 已校验命令名。
	os.Exit(contract.ExitUsage)
}
