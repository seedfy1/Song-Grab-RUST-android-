package linkrules

import (
	"net/url"
	"strings"
)

// Detect 识别一条分享文案里的歌单链接：先取 URL，再按域名提示缩小到源，
// 最后用该源的 _VALID_URL 模式在 music-lib 同口径的 candidates 上逐个尝试。
//
// 返回 reason 仅用于如实告知「为什么没识别出来」，不猜测、不补数据。
func Detect(input string) (Match, string) {
	link := ExtractURL(input)
	if link == "" {
		return Match{}, "empty input"
	}

	// 域名提示：借鉴上游 DetectSource，但改用 net/url 取 Host + 后缀匹配，
	// 避免把路径/查询里出现的 "163.com" 之类当成域名。
	u, err := url.Parse(link)
	hasHost := err == nil && u.Host != ""
	var hostHints []Rule
	if hasHost {
		for _, r := range Rules {
			if HostMatches(u.Hostname(), r.HostHints) {
				hostHints = append(hostHints, r)
			}
		}
	}
	// 有域名但不在 7 源后缀白名单里：直接如实拒绝，不能回退到全部规则乱命中
	// （否则 https://example.com/playlist/1 会被网易的兜底模式误收）。
	if hasHost && len(hostHints) == 0 {
		return Match{Original: link, Kind: KindUnknown}, "域名不在 7 源白名单内"
	}
	// 无域名（裸 id / 纯文本）时只走裸 id 兜底，不套用任何 URL 模式。
	if !hasHost {
		return bareID(link)
	}

	for _, r := range hostHints {
		cands := Candidates(link)
		for pi, p := range r.Patterns {
			for _, cand := range cands {
				// 兜底型 query 模式（如 [?&]id=）必须确认这段文本指向歌单，
				// 否则网易单曲 #/song?id= 会被误判成歌单（music-lib 自身也用 kind 门禁）。
				if pi > 0 && KindOf(cand) != KindPlaylist {
					continue
				}
				m := p.FindStringSubmatch(cand)
				if len(m) < 2 {
					continue
				}
				// 与 music-lib 一致：多捕获组时取最后一个（可选前缀组不参与 ID）。
				id := strings.TrimSpace(m[len(m)-1])
				if id == "" {
					continue
				}
				return Match{
					Source: r.Source, Label: r.Label, Kind: KindPlaylist, ID: id,
					Original: link, Canonical: r.Canonical(id),
					MatchedBy: p.String(), Note: r.Note,
				}, ""
			}
		}
	}

	kind := KindOf(link)
	if kind == KindSong || kind == KindAlbum {
		return Match{Original: link, Kind: kind}, "链接指向单曲/专辑，不是歌单；本工具只解析歌单链接"
	}
	return Match{Original: link, Kind: KindUnknown}, "未匹配到 7 源任一歌单链接形态"
}

// bareID 处理 music-lib 明确允许的「不含 / 的裸 id 直接当歌单 ID」兜底。
// 裸 id 没有任何域名信息，**不猜源**：返回空 source 并要求调用方用 --source 显式消歧，
// 否则会把同一个 "123456" 在 migu / joox 之间任意指派（瞎编）。
func bareID(link string) (Match, string) {
	if link == "" || strings.Contains(link, "/") {
		return Match{Original: link, Kind: KindUnknown}, "不是可识别的歌单链接或裸 id"
	}
	return Match{
		Original: link, Kind: KindPlaylist, ID: link, MatchedBy: "bare-id-ambiguous",
	}, "裸 id 无域名信息，请用 --source 在 migu / joox 中显式指定"
}

// WithSource 用显式 --source 给歧义裸 id 补归属（只接受 BareIDSources 中的源）。
func WithSource(m Match, source string) (Match, string) {
	r, ok := RuleFor(source)
	if !ok {
		return m, "unknown source: " + source
	}
	if !BareIDSources[r.Source] {
		return m, "源 " + r.Source + " 不接受裸 id；请贴完整歌单链接"
	}
	if r.Source == "joox" && len(m.ID) <= 8 {
		return m, "joox 裸 id 需长于 8 字符"
	}
	m.Source, m.Label = r.Source, r.Label
	m.Canonical, m.Note = r.Canonical(m.ID), r.Note
	m.MatchedBy = "bare-id+--source"
	return m, ""
}

// DetectAll 批量识别，失败项也保留在结果里（借鉴 PlaylistAggregatorLite 的「各来源状态」）。
func DetectAll(inputs []string) []Match {
	out := make([]Match, 0, len(inputs))
	for _, in := range inputs {
		m, _ := Detect(in)
		out = append(out, m)
	}
	return out
}
