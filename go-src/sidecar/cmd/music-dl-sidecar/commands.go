package main

import (
	"encoding/json"
	"fmt"
	"strings"

	"github.com/guohuiyuan/music-lib/model"
	"github.com/guohuiyuan/music-lib/provider"

	"songgrab/music-dl-sidecar/internal/contract"
	"songgrab/music-dl-sidecar/internal/registry"
)

var commands = []string{
	"sources", "version", "help", "qualities", "search", "resolve", "lyrics", "parse",
	"playlist-search", "playlist-songs", "playlist-parse",
	"album-search", "album-songs", "album-parse",
	"toplists", "toplist-songs", "categories", "category-playlists",
	"recommend", "user-playlists", "hot-songs", "qr-create", "qr-check",
	"search-server", // 常驻本地 HTTP sidecar，契约例外见 docs/CONTRACT.md
}

func commandList() []string { return append([]string(nil), commands...) }

func detail(code, message string, exit int) *contract.ErrorDetail {
	return &contract.ErrorDetail{Code: code, Message: message, Exit: exit}
}

func usageErr(message string) *contract.ErrorDetail {
	return detail(contract.CodeUsage, message, contract.ExitUsage)
}

func unsupportedErr(what string) *contract.ErrorDetail {
	return detail(contract.CodeUnsupported, what, contract.ExitUnsupported)
}

func classified(err error) *contract.ErrorDetail {
	code, exit := contract.Classify(err)
	return detail(code, err.Error(), exit)
}

func fail(d *contract.ErrorDetail) (interface{}, *contract.ErrorDetail) { return nil, d }

func needValue(name, value string) *contract.ErrorDetail {
	if strings.TrimSpace(value) == "" {
		return usageErr("missing --" + name)
	}
	return nil
}

func requireSource(opt options) (string, *contract.ErrorDetail) {
	source := registry.NormalizeSource(opt.Source)
	if source == "" {
		return "", usageErr("missing --source")
	}
	if _, ok := registry.Definitions[source]; !ok {
		return "", usageErr(fmt.Sprintf("unknown source: %s (see sources command)", source))
	}
	return source, nil
}

func needClient(opt options, store cookieStore) (string, registry.Client, *contract.ErrorDetail) {
	source, bad := requireSource(opt)
	if bad != nil {
		return "", nil, bad
	}
	client, ok := registry.For(source, store.Get(source))
	if !ok {
		return "", nil, unsupportedErr("source client unavailable: " + source)
	}
	return source, client, nil
}

// songFor：优先用 --song 回填的完整 Song（来自 search 结果），否则只构造 id+source。
// 强制覆盖 Source，避免传入 JSON 与 --source 不一致造成路由错乱。
func songFor(opt options, source string) (*model.Song, *contract.ErrorDetail) {
	song := &model.Song{ID: strings.TrimSpace(opt.ID), Source: source}
	if strings.TrimSpace(opt.SongJSON) != "" {
		if err := json.Unmarshal([]byte(opt.SongJSON), song); err != nil {
			return nil, usageErr("invalid --song json: " + err.Error())
		}
		song.Source = source
	}
	if song.ID == "" {
		return nil, usageErr("missing --id (or --song with id)")
	}
	return song, nil
}

func songsOrEmpty(list []model.Song) []model.Song {
	if list == nil {
		return []model.Song{}
	}
	return list
}

func playlistsOrEmpty(list []model.Playlist) []model.Playlist {
	if list == nil {
		return []model.Playlist{}
	}
	return list
}

func limitSongs(list []model.Song, limit int) []model.Song {
	list = songsOrEmpty(list)
	if limit > 0 && limit < len(list) {
		return list[:limit]
	}
	return list
}

func capabilities(client registry.Client) []string {
	caps := []string{"search", "parse", "playlist", "lyrics", "download", "quality"}
	if _, ok := client.(provider.AlbumProvider); ok {
		caps = append(caps, "album")
	}
	if _, ok := client.(provider.TopListProvider); ok {
		caps = append(caps, "toplist")
	}
	if _, ok := client.(provider.HotSongProvider); ok {
		caps = append(caps, "hot-songs")
	}
	if _, ok := client.(provider.RecommendedPlaylistProvider); ok {
		caps = append(caps, "recommend")
	}
	if _, ok := client.(registry.CategoryClient); ok {
		caps = append(caps, "category")
	}
	if _, ok := client.(registry.UserPlaylistClient); ok {
		caps = append(caps, "user-playlists")
	}
	return caps
}

func dispatch(cmd string, opt options, store cookieStore) (interface{}, *contract.ErrorDetail) {
	switch cmd {
	case "version":
		return map[string]interface{}{
			"version": cliVersion, "protocol": contract.ProtocolVersion,
		}, nil
	case "help":
		return map[string]interface{}{"commands": commandList()}, nil
	case "sources":
		items := make([]map[string]interface{}, 0, len(registry.Definitions))
		for _, name := range registry.Names() {
			client, ok := registry.For(name, store.Get(name))
			if !ok {
				continue
			}
			choiceCount := 0
			if choices, ok := registry.ChoicesFor(name); ok {
				choiceCount = len(choices)
			}
			items = append(items, map[string]interface{}{
				"name": name, "capabilities": capabilities(client), "quality_options": choiceCount,
			})
		}
		return map[string]interface{}{
			"sources": items, "qr_sources": registry.QRNames(), "protocol": contract.ProtocolVersion,
		}, nil
	case "qr-create", "qr-check":
		return runQR(cmd, opt)
	case "qualities":
		return runQualities(opt, store)
	}

	source, client, bad := needClient(opt, store)
	if bad != nil {
		return fail(bad)
	}
	switch cmd {
	case "search":
		if bad := needValue("keyword", opt.Keyword); bad != nil {
			return fail(bad)
		}
		songs, err := client.Search(opt.Keyword)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"keyword": opt.Keyword, "songs": limitSongs(songs, opt.Limit)}, nil
	case "resolve":
		return runResolve(opt, source, client)
	case "lyrics":
		song, bad := songFor(opt, source)
		if bad != nil {
			return fail(bad)
		}
		text, err := client.GetLyrics(song)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"id": song.ID, "text": text}, nil
	case "parse":
		if bad := needValue("link", opt.Link); bad != nil {
			return fail(bad)
		}
		song, err := client.Parse(opt.Link)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"song": song}, nil
	case "playlist-search":
		if bad := needValue("keyword", opt.Keyword); bad != nil {
			return fail(bad)
		}
		list, err := client.SearchPlaylist(opt.Keyword)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"keyword": opt.Keyword, "playlists": playlistsOrEmpty(list)}, nil
	case "playlist-songs":
		if bad := needValue("id", opt.ID); bad != nil {
			return fail(bad)
		}
		songs, err := client.GetPlaylistSongs(opt.ID)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"id": opt.ID, "songs": limitSongs(songs, opt.Limit)}, nil
	case "playlist-parse":
		if bad := needValue("link", opt.Link); bad != nil {
			return fail(bad)
		}
		playlist, songs, err := client.ParsePlaylist(opt.Link)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"playlist": playlist, "songs": songsOrEmpty(songs)}, nil
	case "album-search", "album-songs", "album-parse":
		album, ok := client.(provider.AlbumProvider)
		if !ok {
			return fail(unsupportedErr("album capability is not implemented by source " + source))
		}
		return runAlbum(cmd, opt, album)
	case "toplists", "toplist-songs":
		charts, ok := client.(provider.TopListProvider)
		if !ok {
			return fail(unsupportedErr("toplist capability is not implemented by source " + source))
		}
		return runTopList(cmd, opt, charts)
	case "categories", "category-playlists":
		categories, ok := client.(registry.CategoryClient)
		if !ok {
			return fail(unsupportedErr("category capability is not implemented by source " + source))
		}
		return runCategory(cmd, opt, categories)
	case "recommend":
		recommend, ok := client.(provider.RecommendedPlaylistProvider)
		if !ok {
			return fail(unsupportedErr("recommend capability is not implemented by source " + source))
		}
		list, err := recommend.GetRecommendedPlaylists()
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"playlists": playlistsOrEmpty(list)}, nil
	case "user-playlists":
		user, ok := client.(registry.UserPlaylistClient)
		if !ok {
			return fail(unsupportedErr("user-playlists capability is not implemented by source " + source))
		}
		list, err := user.GetUserPlaylists(opt.Page, opt.Limit)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"playlists": playlistsOrEmpty(list)}, nil
	case "hot-songs":
		hot, ok := client.(provider.HotSongProvider)
		if !ok {
			return fail(unsupportedErr("hot-songs capability is not implemented by source " + source))
		}
		songs, err := hot.GetHotSongs(opt.Limit)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"songs": songsOrEmpty(songs)}, nil
	default:
		return fail(usageErr("unknown command: " + cmd + " (see help command)"))
	}
}

func runQualities(opt options, store cookieStore) (interface{}, *contract.ErrorDetail) {
	source, bad := requireSource(opt)
	if bad != nil {
		return fail(bad)
	}
	options := []model.AudioQualityOption{}
	if opt.Available {
		client, ok := registry.For(source, store.Get(source))
		if !ok {
			return fail(unsupportedErr("source client unavailable: " + source))
		}
		available, err := client.AvailableQualityOptions()
		if err != nil {
			return fail(classified(err))
		}
		options = append(options, available...)
	} else {
		choices, ok := registry.ChoicesFor(source)
		if !ok {
			return fail(unsupportedErr("quality options are not declared by source " + source))
		}
		options = append(options, choices...)
	}
	return map[string]interface{}{"options": options, "available_only": opt.Available}, nil
}

type resolveData struct {
	Source  string `json:"source"`
	ID      string `json:"id"`
	Quality string `json:"quality"`
	URL     string `json:"url"`
	Ext     string `json:"ext"`
	Bitrate int    `json:"bitrate"`
}

func runResolve(opt options, source string, client registry.Client) (interface{}, *contract.ErrorDetail) {
	song, bad := songFor(opt, source)
	if bad != nil {
		return fail(bad)
	}
	requested := strings.TrimSpace(opt.Quality)
	if requested == "" {
		requested = string(model.AudioQualityAuto)
	}
	url, err := registry.DownloadURLWithQualityFallback(client, song, requested)
	if err != nil {
		return fail(classified(err))
	}
	out := resolveData{Source: source, ID: song.ID, Quality: requested, URL: url}
	// ext / bitrate 是按档位表查出来的推导值，不是服务端返回的元信息；auto 时留空。
	if option, ok := registry.QualityOptionFor(source, requested); ok {
		out.Ext = option.Format
		out.Bitrate = option.Bitrate
	}
	return out, nil
}

func runAlbum(cmd string, opt options, album provider.AlbumProvider) (interface{}, *contract.ErrorDetail) {
	switch cmd {
	case "album-search":
		if bad := needValue("keyword", opt.Keyword); bad != nil {
			return fail(bad)
		}
		list, err := album.SearchAlbum(opt.Keyword)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"keyword": opt.Keyword, "playlists": playlistsOrEmpty(list)}, nil
	case "album-songs":
		if bad := needValue("id", opt.ID); bad != nil {
			return fail(bad)
		}
		songs, err := album.GetAlbumSongs(opt.ID)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"id": opt.ID, "songs": limitSongs(songs, opt.Limit)}, nil
	default: // album-parse
		if bad := needValue("link", opt.Link); bad != nil {
			return fail(bad)
		}
		playlist, songs, err := album.ParseAlbum(opt.Link)
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"playlist": playlist, "songs": songsOrEmpty(songs)}, nil
	}
}

func runTopList(cmd string, opt options, charts provider.TopListProvider) (interface{}, *contract.ErrorDetail) {
	if cmd == "toplists" {
		list, err := charts.GetTopLists()
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"toplists": list}, nil
	}
	if bad := needValue("id", opt.ID); bad != nil {
		return fail(bad)
	}
	songs, err := charts.GetTopListSongs(opt.ID)
	if err != nil {
		return fail(classified(err))
	}
	return map[string]interface{}{"id": opt.ID, "songs": limitSongs(songs, opt.Limit)}, nil
}

func runCategory(cmd string, opt options, categories registry.CategoryClient) (interface{}, *contract.ErrorDetail) {
	if cmd == "categories" {
		list, err := categories.GetPlaylistCategories()
		if err != nil {
			return fail(classified(err))
		}
		if list == nil {
			list = []model.PlaylistCategory{}
		}
		return map[string]interface{}{"categories": list}, nil
	}
	if bad := needValue("category", opt.Category); bad != nil {
		return fail(bad)
	}
	list, err := categories.GetCategoryPlaylists(opt.Category, opt.Page, opt.Limit)
	if err != nil {
		return fail(classified(err))
	}
	return map[string]interface{}{"category": opt.Category, "playlists": playlistsOrEmpty(list)}, nil
}

func runQR(cmd string, opt options) (interface{}, *contract.ErrorDetail) {
	source := registry.NormalizeSource(opt.Source)
	if source == "" {
		return fail(usageErr("missing --source"))
	}
	def, ok := registry.QRDefinitions[source]
	if !ok {
		return fail(unsupportedErr("qr login is not available for source " + source + " (see sources command)"))
	}
	if cmd == "qr-create" {
		session, err := def.Create()
		if err != nil {
			return fail(classified(err))
		}
		return map[string]interface{}{"session": session}, nil
	}
	if bad := needValue("key", opt.Key); bad != nil {
		return fail(bad)
	}
	result, err := def.Check(opt.Key)
	if err != nil {
		return fail(classified(err))
	}
	return map[string]interface{}{"result": result}, nil
}
