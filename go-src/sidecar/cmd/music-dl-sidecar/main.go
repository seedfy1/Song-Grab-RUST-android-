// music-dl-sidecar：从 go-music-dl 拆出的音源 sidecar CLI。
// 只做 stdio IPC：stdout 一行 JSON，stderr 仅诊断日志；不开窗、不起 Web 服务、不落数据库。
package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"strings"

	"songgrab/music-dl-sidecar/internal/contract"
	"songgrab/music-dl-sidecar/internal/registry"
)

const cliVersion = "0.1.0"

type options struct {
	Source     string
	Keyword    string
	ID         string
	Quality    string
	Link       string
	CookieFile string
	SongJSON   string
	Key        string
	Category   string
	Limit      int
	Page       int
	Available  bool
	ShowVer    bool
}

type cookieStore map[string]string

// loadCookies：环境变量 MUSIC_DL_COOKIE_<SOURCE> 打底，--cookie-file 的
// {"source":"cookie文本"} JSON 覆盖。命令行里永远只出现文件路径，不出现 cookie 值。
func loadCookies(path string) (cookieStore, error) {
	store := cookieStore{}
	for _, name := range registry.Names() {
		key := "MUSIC_DL_COOKIE_" + strings.ToUpper(name)
		if value := strings.TrimSpace(os.Getenv(key)); value != "" {
			store[name] = value
		}
	}
	if strings.TrimSpace(path) == "" {
		return store, nil
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		return nil, fmt.Errorf("read cookie file: %w", err)
	}
	var values map[string]string
	if err := json.Unmarshal(raw, &values); err != nil {
		return nil, fmt.Errorf("parse cookie file: %w", err)
	}
	for source, value := range values {
		name := registry.NormalizeSource(source)
		if name == "" {
			continue
		}
		store[name] = strings.TrimSpace(value)
	}
	return store, nil
}

func (s cookieStore) Get(source string) string {
	return s[registry.NormalizeSource(source)]
}

func usage(w *os.File) {
	fmt.Fprintln(w, "music-dl-sidecar <command> [flags]  (command must be the first argument)")
	fmt.Fprintln(w, "commands: "+strings.Join(commandList(), ", "))
	fmt.Fprintln(w, "flags: --source --keyword --id --quality --link --cookie-file --song --key --category --limit --page --available --version")
}

func run(argv []string) int {
	if len(argv) == 0 {
		usage(os.Stderr)
		contract.Write(contract.Err("", "", contract.CodeUsage, "missing command", contract.ExitUsage))
		return contract.ExitUsage
	}
	cmd := strings.ToLower(strings.TrimSpace(argv[0]))
	fs := flag.NewFlagSet("music-dl-sidecar", flag.ContinueOnError)
	fs.SetOutput(os.Stderr)
	var opt options
	fs.StringVar(&opt.Source, "source", "", "音源名，见 sources 命令")
	fs.StringVar(&opt.Keyword, "keyword", "", "搜索关键词")
	fs.StringVar(&opt.ID, "id", "", "歌曲/歌单/榜单/专辑 id")
	fs.StringVar(&opt.Quality, "quality", "", "音质档位，见 qualities 命令；空为 auto")
	fs.StringVar(&opt.Link, "link", "", "歌曲/歌单/专辑原始链接")
	fs.StringVar(&opt.CookieFile, "cookie-file", "", "cookie JSON 文件路径（只传路径，不传值）")
	fs.StringVar(&opt.SongJSON, "song", "", "完整 model.Song JSON（来自 search 结果），用于需要完整元信息的取链")
	fs.StringVar(&opt.Key, "key", "", "扫码登录会话 key")
	fs.StringVar(&opt.Category, "category", "", "歌单分类 id")
	fs.IntVar(&opt.Limit, "limit", 0, "条数上限（0 表示由音源决定）")
	fs.IntVar(&opt.Page, "page", 1, "页码")
	fs.BoolVar(&opt.Available, "available", false, "qualities 命令改为探测当前账号可用档位（联网）")
	fs.BoolVar(&opt.ShowVer, "version", false, "显示版本")
	if err := fs.Parse(argv[1:]); err != nil {
		contract.Write(contract.Err(cmd, "", contract.CodeUsage, err.Error(), contract.ExitUsage))
		return contract.ExitUsage
	}
	if opt.ShowVer {
		cmd = "version"
	}
	store, err := loadCookies(opt.CookieFile)
	if err != nil {
		contract.Write(contract.Err(cmd, opt.Source, contract.CodeUsage, err.Error(), contract.ExitUsage))
		return contract.ExitUsage
	}
	// search-server 是常驻本地 HTTP sidecar：stdout 只写 PORT:<port>，不走一行 JSON 信封。
	if cmd == "search-server" {
		if err := runSearchServer(os.Stdout, lookupFor(store)); err != nil {
			fmt.Fprintln(os.Stderr, err)
			return contract.ExitGeneric
		}
		return contract.ExitOK
	}
	data, detail := dispatch(cmd, opt, store)
	if detail != nil {
		contract.Write(contract.Err(cmd, opt.Source, detail.Code, detail.Message, detail.Exit))
		return detail.Exit
	}
	contract.Write(contract.Ok(cmd, opt.Source, data))
	return contract.ExitOK
}

func main() {
	os.Exit(run(os.Args[1:]))
}
