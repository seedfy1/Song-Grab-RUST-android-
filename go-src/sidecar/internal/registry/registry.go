// Package registry 是从 go-music-dl/core/sources.go 拆出的音源注册层。
//
// 与上游的差别：不再依赖 CookieManager(gorm/sqlite)、Web 设置、TUI 与 HTTP 服务；
// cookie 由调用方以字符串传入，音源能力原样来自 music-lib。
package registry

import (
	"sort"
	"strings"

	"github.com/guohuiyuan/music-lib/bilibili"
	"github.com/guohuiyuan/music-lib/joox"
	"github.com/guohuiyuan/music-lib/kugou"
	"github.com/guohuiyuan/music-lib/kuwo"
	"github.com/guohuiyuan/music-lib/migu"
	"github.com/guohuiyuan/music-lib/model"
	"github.com/guohuiyuan/music-lib/netease"
	"github.com/guohuiyuan/music-lib/qq"
)

// Client 是上游 core.sourceClient 与 core.accountAudioQualityProvider 的合并。
// music-lib 的 7 个音源客户端均实现全部方法（含 stub 实现的可选能力）。
type Client interface {
	Search(string) ([]model.Song, error)
	SearchPlaylist(string) ([]model.Playlist, error)
	GetPlaylistSongs(string) ([]model.Song, error)
	GetDownloadURL(*model.Song) (string, error)
	GetLyrics(*model.Song) (string, error)
	Parse(string) (*model.Song, error)
	ParsePlaylist(string) (*model.Playlist, []model.Song, error)
	AvailableQualityOptions() ([]model.AudioQualityOption, error)
	GetDownloadURLWithQuality(*model.Song, string) (string, error)
}

// 上游 core 中自定义的扩展能力接口（provider 包未覆盖的两组）。
type CategoryClient interface {
	GetPlaylistCategories() ([]model.PlaylistCategory, error)
	GetCategoryPlaylists(string, int, int) ([]model.Playlist, error)
}

type UserPlaylistClient interface {
	GetUserPlaylists(int, int) ([]model.Playlist, error)
}

type Definition struct {
	Choices  func() []model.AudioQualityOption
	Provider func(cookie string) Client
}

func define[T Client](newClient func(string) T, choices func() []model.AudioQualityOption) Definition {
	return Definition{
		Choices: choices,
		Provider: func(cookie string) Client { return newClient(cookie) },
	}
}

var Definitions = map[string]Definition{
	"qq":       define(qq.New, qq.ListQualityOptions),
	"netease":  define(netease.New, netease.ListQualityOptions),
	"kugou":    define(kugou.New, kugou.ListQualityOptions),
	"kuwo":     define(kuwo.New, kuwo.ListQualityOptions),
	"migu":     define(migu.New, migu.ListQualityOptions),
	"joox":     define(joox.New, joox.ListQualityOptions),
	"bilibili": define(bilibili.New, bilibili.ListQualityOptions),
}

// Names 返回固定顺序的音源名，保证 sources 命令输出稳定。
func Names() []string {
	names := make([]string, 0, len(Definitions))
	for name := range Definitions {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}

func NormalizeSource(source string) string {
	return strings.ToLower(strings.TrimSpace(source))
}

// For 每次构造新客户端，以读取最新 cookie（与上游「Construct a fresh client」一致）。
func For(source, cookie string) (Client, bool) {
	def, ok := Definitions[NormalizeSource(source)]
	if !ok {
		return nil, false
	}
	return def.Provider(cookie), true
}

func ChoicesFor(source string) ([]model.AudioQualityOption, bool) {
	def, ok := Definitions[NormalizeSource(source)]
	if !ok || def.Choices == nil {
		return nil, false
	}
	return append([]model.AudioQualityOption(nil), def.Choices()...), true
}

// QR 登录源：包级函数，不需要 cookie。qq_wx 是 qq 包的微信登录分支。
var QRDefinitions = map[string]struct {
	Create func() (*model.QRLoginSession, error)
	Check  func(string) (*model.QRLoginResult, error)
}{
	"netease":  {netease.CreateQRLogin, netease.CheckQRLogin},
	"qq":       {qq.CreateQRLogin, qq.CheckQRLogin},
	"qq_wx":    {qq.CreateWXQRLogin, qq.CheckWXQRLogin},
	"kugou":    {kugou.CreateQRLogin, kugou.CheckQRLogin},
	"bilibili": {bilibili.CreateQRLogin, bilibili.CheckQRLogin},
}

func QRNames() []string {
	names := make([]string, 0, len(QRDefinitions))
	for name := range QRDefinitions {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}
