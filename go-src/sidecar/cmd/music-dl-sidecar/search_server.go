// 本文件拆自 go-music-dl/cmd/music-dl/search_server.go（隐藏命令 search-server）。
//
// 这是上游 music-dl.exe 里已经存在的 sidecar 形态：父进程启动本程序后从 stdout
// 读 PORT:<port>，再用 127.0.0.1:<port>/search 做本地 HTTP 查询。
// 本实现保持契约逐字段一致，只把 core.GetSearchFunc / core.LoadSourceCookies
// 换成本包 registry 的音源注册表与 cookieStore，从而不依赖 gorm/sqlite 配置库。
package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/guohuiyuan/music-lib/model"

	"songgrab/music-dl-sidecar/internal/registry"
)

// 与上游 searchServerSong 完全一致：只暴露 8 个字段，不透传 Song.Extra / URL。
type searchServerSong struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	Artist   string `json:"artist"`
	Album    string `json:"album"`
	Duration int    `json:"duration"`
	Source   string `json:"source"`
	Cover    string `json:"cover"`
}

type searchFunc func(string) ([]model.Song, error)
type searchProviderLookup func(string) searchFunc

// lookupFor 等价于上游 core.GetSearchFunc：未知源返回 nil，调用方跳过。
// 每次查找都构造新 client，以读取当前 cookie（与上游 clientFor 口径一致）。
func lookupFor(store cookieStore) searchProviderLookup {
	return func(source string) searchFunc {
		name := registry.NormalizeSource(source)
		client, ok := registry.For(name, store.Get(name))
		if !ok {
			return nil
		}
		return client.Search
	}
}

func newSearchServerHandler(lookup searchProviderLookup) http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("/search", func(w http.ResponseWriter, r *http.Request) {
		handleSearchServerRequest(w, r, lookup)
	})
	return mux
}

func handleSearchServerRequest(w http.ResponseWriter, r *http.Request, lookup searchProviderLookup) {
	if r.Method != http.MethodGet {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	keyword := strings.TrimSpace(r.URL.Query().Get("keyword"))
	sourcesParam := strings.TrimSpace(r.URL.Query().Get("sources"))
	if keyword == "" {
		http.Error(w, "missing keyword", http.StatusBadRequest)
		return
	}
	if sourcesParam == "" {
		http.Error(w, "missing sources", http.StatusBadRequest)
		return
	}
	sources := strings.Split(sourcesParam, ",")
	var (
		mu      sync.Mutex
		wg      sync.WaitGroup
		results []searchServerSong
	)
	for _, source := range sources {
		source = strings.TrimSpace(source)
		if source == "" {
			continue
		}
		search := lookup(source)
		if search == nil {
			continue
		}
		wg.Add(1)
		go func() {
			defer wg.Done()
			songs, err := search(keyword)
			if err != nil {
				return // 与上游一致：单源失败静默跳过，不破坏其他源结果
			}
			mu.Lock()
			defer mu.Unlock()
			for _, song := range songs {
				results = append(results, searchServerSong{
					ID: song.ID, Name: song.Name, Artist: song.Artist, Album: song.Album,
					Duration: song.Duration, Source: source, Cover: song.Cover,
				})
			}
		}()
	}
	wg.Wait()
	sort.Slice(results, func(i, j int) bool {
		if results[i].Source != results[j].Source {
			return results[i].Source < results[j].Source
		}
		return results[i].Name < results[j].Name
	})
	w.Header().Set("Access-Control-Allow-Origin", "*")
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"keyword": keyword,
		"sources": sources,
		"songs":   results,
		"total":   len(results),
	})
}

// runSearchServer 是常驻入口：stdout 第一行 PORT:<port> 后不再写业务 JSON。
func runSearchServer(stdout io.Writer, lookup searchProviderLookup) error {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return fmt.Errorf("listen for local search: %w", err)
	}
	defer func() { _ = listener.Close() }()
	port := listener.Addr().(*net.TCPAddr).Port
	if _, err := fmt.Fprintf(stdout, "PORT:%d\n", port); err != nil {
		return fmt.Errorf("write local search port: %w", err)
	}
	if syncer, ok := stdout.(interface{ Sync() error }); ok {
		_ = syncer.Sync()
	}
	server := &http.Server{
		Handler:      newSearchServerHandler(lookup),
		ReadTimeout:  30 * time.Second,
		WriteTimeout: 60 * time.Second,
	}
	if err := server.Serve(listener); err != nil && !errors.Is(err, http.ErrServerClosed) {
		return fmt.Errorf("serve local search: %w", err)
	}
	return nil
}
