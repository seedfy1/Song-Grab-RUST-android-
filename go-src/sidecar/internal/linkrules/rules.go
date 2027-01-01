// Package linkrules 是「7 源歌单链接解析」的识别/归一化层。
//
// 设计借鉴 yt-dlp 的 extractor 注册表：每个音源声明一组 `_VALID_URL` 形态的模式，
// 由 Detect() 统一分发（suitable）；与 yt-dlp 的差别是这里只做 URL 层的识别与 ID 抽取，
// 真正的歌单内容仍交给 music-lib 的 Client.ParsePlaylist（与本仓 registry 复用同一客户端）。
//
// 规则来源（逐条见 rules.go 的 Evidence 字段，不臆造链接形态）：
//   - music-lib@v1.1.3-0.20261223113343-cd52402dbd15 各源 playlist.go 的 ParsePlaylist 正则；
//   - 上游 go-music-dl/core/service.go 的 DetectSource（域名提示）、GetOriginalLink（canonical 模板）
//     与 sourceCookieHostSuffixes（域名后缀白名单）；
//   - go-music-dl/core/sources.go 的 GetParsePlaylistFunc / GetPlaylistDetailFunc 分派口径；
//   - go-music-dl/core/bilibili_favorites.go 的 B 站收藏夹/短链识别口径。
//
// 归一化借鉴 MDN URL / URLSearchParams：用 net/url 解析并分别读 Scheme/Host/Path/RawQuery/Fragment，
// 不手撕字符串；fragment 内的 SPA 路由按 music-lib/netease.parseNeteaseLink 的 candidates 思路处理。
package linkrules

import (
	"net/url"
	"regexp"
	"strings"
)

// Kind 是链接指向的资源类型。本工具只把 KindPlaylist 交给 ParsePlaylist；
// 单曲/专辑只识别出来并如实报告，不冒充歌单（避免"列得出名字"当成"能解析"）。
type Kind string

const (
	KindPlaylist Kind = "playlist"
	KindSong     Kind = "song"
	KindAlbum    Kind = "album"
	KindUnknown  Kind = "unknown"
)

// Rule 对应 yt-dlp 里一个 extractor 的 `_VALID_URL` 集合 + IE_NAME。
type Rule struct {
	Source    string
	Label     string
	HostHints []string          // 域名后缀提示（上游 DetectSource / sourceCookieHostSuffixes 口径）
	Patterns  []*regexp.Regexp  // 有序：先具体后兜底，与 music-lib ParsePlaylist 的 patterns 顺序一致
	Canonical func(id string) string
	Evidence  string // 取证来源，供静态断言核对
	Note      string // 能力/限制如实标注
}

// Match 是一次识别结果。Original 保留原始链接、Canonical 只用于展示与去重。
type Match struct {
	Source    string `json:"source"`
	Label     string `json:"label"`
	Kind      Kind   `json:"kind"`
	ID        string `json:"id"`
	Original  string `json:"original"`
	Canonical string `json:"canonical"`
	MatchedBy string `json:"matchedBy"`
	Note      string `json:"note,omitempty"`
}

var rx = regexp.MustCompile

// Rules 是 7 个音源的唯一事实源，顺序固定（与 l0/source_catalog.rs 的 SOURCES 对齐）。
var Rules = []Rule{
	{
		Source: "bilibili", Label: "B站",
		HostHints: []string{"bilibili.com", "b23.tv"},
		Patterns: []*regexp.Regexp{
			rx(`(BV[0-9A-Za-z]+)`),                                    // music-lib/bilibili/playlist.go ParsePlaylist
			rx(`medialist/(?:detail|play)/ml([1-9][0-9]*)`),          // 上游 bilibili_favorites.go biliFolderPath
			rx(`(?:^|/)(?:favlist|fav|list/ml|favfolder|favresource)([1-9][0-9]*)`),
			rx(`[?&]fid=([1-9][0-9]*)`),                               // 空间链接带 fid 优先打开指定收藏夹
		},
		Canonical: func(id string) string {
			if strings.HasPrefix(id, "BV") {
				return "https://www.bilibili.com/video/" + id
			}
			return "https://www.bilibili.com/medialist/detail/ml" + id
		},
		Evidence: "music-lib/bilibili/playlist.go ParsePlaylist `(BV\\w+)`; go-music-dl/core/bilibili_favorites.go biliFolderPath / biliShareURL; core/service.go GetOriginalLink(bilibili)",
		Note:     "BV 形态走合集/分P；medialist/ml 形态为收藏夹，上游以 fav:<mediaID> 命名空间路由。b23.tv 短链需一次重定向展开，本层不联网。",
	},
	{
		Source: "netease", Label: "网易云",
		HostHints: []string{"163.com", "126.net"},
		Patterns: []*regexp.Regexp{
			rx(`(?:#?/?)playlist(?:\?|/)(?:[^\d]*)?(\d+)`),
			rx(`[?&]id=(\d+)`), // 需配合 path/fragment 含 playlist，见 detect.go 的 kind 判定
		},
		Canonical: func(id string) string { return "https://music.163.com/#/playlist?id=" + id },
		Evidence:  "music-lib/netease/netease.go parseNeteaseLink/parseNeteaseLinkCandidate（segments 判 kind + query 的 id）; core/service.go GetOriginalLink(netease, playlist)",
		Note:      "SPA 链接把 /playlist?id= 放在 fragment 里；music-lib 用 candidates（原串 / path?query / fragment）逐个尝试，本层同口径。",
	},
	{
		Source: "qq", Label: "QQ音乐",
		HostHints: []string{"qq.com", "gtimg.cn", "qpic.cn"},
		Patterns: []*regexp.Regexp{
			rx(`(?:^|/)playlist/(\d+)(?:[/?#]|$)`),
			rx(`[?&](?:id|disstid|dissid)=(\d+)`),
		},
		Canonical: func(id string) string { return "https://y.qq.com/n/ryqq/playlist/" + id },
		Evidence:  "music-lib/qq/playlist.go extractQQPlaylistID（url.Parse + segments + normalizeQQPlaylistID）; core/service.go GetOriginalLink(qq, playlist)",
		Note:      "id 必须纯数字（normalizeQQPlaylistID 逐 rune 校验）；仅当 path 含 playlist 时才取 query 的 id/disstid/dissid。",
	},
	{
		Source: "kugou", Label: "酷狗",
		HostHints: []string{"kugou.com", "kugou.net", "kgimg.com"},
		Patterns: []*regexp.Regexp{
			rx(`special/single/(\d+)\.html`),
			rx(`songlist/(gcid_[a-zA-Z0-9]+)`),
		},
		Canonical: func(id string) string {
			if strings.HasPrefix(id, "gcid_") {
				return "" // 上游 GetOriginalLink 对 cloudlist 前缀返回空串，不伪造
			}
			return "https://www.kugou.com/yy/special/single/" + id + ".html"
		},
		Evidence: "music-lib/kugou/playlist.go ParsePlaylist 两分支; core/service.go GetOriginalLink(kugou, playlist)",
		Note:     "酷狗普通歌单未登录受官方限制可能只出前 10 首；gcid_ 形态的 canonical 上游为空，如实留空。",
	},
	{
		Source: "kuwo", Label: "酷我",
		HostHints: []string{"kuwo.cn", "kuwo.com", "kwcdn.com"},
		Patterns: []*regexp.Regexp{
			rx(`playlist_detail/(\d+)`),
		},
		Canonical: func(id string) string { return "http://www.kuwo.cn/playlist_detail/" + id },
		Evidence:  "music-lib/kuwo/playlist.go ParsePlaylist `playlist_detail/(\\d+)`; core/service.go GetOriginalLink(kuwo, playlist)",
		Note:      "仅数字 id 一种形态。",
	},
	{
		Source: "migu", Label: "咪咕",
		HostHints: []string{"migu.cn", "migumusic.com", "12530.com"},
		Patterns: []*regexp.Regexp{
			rx(`playlistId=(\d+)`),
			rx(`musicListId=(\d+)`),
			rx(`(?:playlist|songlist)/(\d+)`),
		},
		Canonical: func(id string) string {
			return "https://music.migu.cn/v5/#/playlist?playlistId=" + id + "&playlistType=ordinary"
		},
		Evidence: "music-lib/migu/playlist.go ParsePlaylist 三 patterns + 裸 id 兜底; core/service.go GetOriginalLink(migu, playlist)",
		Note:     "canonical 在 fragment 里带 playlistId；music-lib 允许不含 / 的裸 id 直接当歌单 ID。",
	},
	{
		Source: "joox", Label: "JOOX",
		HostHints: []string{"joox.com", "jooxcdn.com"},
		Patterns: []*regexp.Regexp{
			rx(`joox\.com/.*/playlist/([^/?#]+)`),
			rx(`(?:playlistid|playlist_id|id)=([^&]+)`),
		},
		Canonical: func(id string) string { return "https://www.joox.com/hk/playlist/" + id },
		Evidence:  "music-lib/joox/playlist.go ParsePlaylist 两 patterns + 裸 id 兜底(len>8 且无 /); core/service.go GetOriginalLink(joox, playlist)",
		Note:      "README 标注歌单支持 OpenJOOX 接口和网页数据兜底；canonical 用 hk 站点与上游模板一致。",
	},
}

// BareIDSources 是 music-lib 允许「不含 / 的裸 id 直接当歌单 ID」的源。
var BareIDSources = map[string]bool{
	"migu": true, "joox": true,
}

// RuleFor 按 source key 取规则。
func RuleFor(source string) (Rule, bool) {
	for _, r := range Rules {
		if r.Source == strings.ToLower(strings.TrimSpace(source)) {
			return r, true
		}
	}
	return Rule{}, false
}

// Sources 返回固定顺序的 7 个音源键（与 l0/source_catalog.rs SOURCES 一致）。
func Sources() []string {
	out := make([]string, 0, len(Rules))
	for _, r := range Rules {
		out = append(out, r.Source)
	}
	return out
}

var shareURL = rx(`https?://(?:[a-zA-Z0-9-]+\.)*[a-zA-Z0-9-]+\.[a-zA-Z]{2,}[^\s，。】）"']*`)

// ExtractURL 从分享文案里抽出第一个 http(s) 链接；没有则把整个输入 trim 后当作链接/id。
// 借鉴上游 BilibiliShareURL 的 biliShareURL 正则做法，泛化到全部 7 源，不联网跟随短链。
func ExtractURL(input string) string {
	s := strings.TrimSpace(input)
	if s == "" {
		return ""
	}
	if m := shareURL.FindString(s); m != "" {
		return m
	}
	return s
}

// HostMatches 用「等于或子域」判断，避免上游 DetectSource 的 strings.Contains 把
// 路径/查询里的 "163.com" 误判成域名（上游 sourceCookieHostAllowed 即此口径）。
func HostMatches(host string, hints []string) bool {
	host = strings.ToLower(strings.TrimSuffix(strings.TrimSpace(host), "."))
	for _, h := range hints {
		h = strings.ToLower(strings.TrimSpace(h))
		if host == h || strings.HasSuffix(host, "."+h) {
			return true
		}
	}
	return false
}

// Candidates 返回 music-lib 同口径的候选串：原链接、path?query、fragment。
// netease / migu 的 SPA 把 /playlist?... 放在 fragment 里，不做这一步会漏判。
func Candidates(link string) []string {
	out := []string{link}
	u, err := url.Parse(link)
	if err != nil {
		return out
	}
	if u.Path != "" && u.Path != "/" {
		p := u.Path
		if u.RawQuery != "" {
			p += "?" + u.RawQuery
		}
		out = append(out, p)
	}
	if f := strings.TrimSpace(strings.TrimPrefix(u.Fragment, "!")); f != "" {
		out = append(out, f)
	}
	return out
}

// KindOf 只做「这段链接文本指向哪类资源」的保守判定，与 music-lib 的 kind 常量对齐。
func KindOf(text string) Kind {
	low := strings.ToLower(text)
	switch {
	case strings.Contains(low, "playlist") || strings.Contains(low, "songlist") ||
		strings.Contains(low, "tracklist") || strings.Contains(low, "special/single") ||
		strings.Contains(low, "playlist_detail") || strings.Contains(low, "/dj/") ||
		strings.Contains(low, "medialist/detail/ml") || strings.Contains(low, "favlist"):
		return KindPlaylist
	case strings.Contains(low, "album"):
		return KindAlbum
	case strings.Contains(low, "song") || strings.Contains(low, "/track/") ||
		strings.Contains(low, "play_detail") || strings.Contains(low, "/video/"):
		return KindSong
	}
	return KindUnknown
}
