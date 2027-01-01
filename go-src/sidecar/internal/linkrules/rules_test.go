package linkrules

import "testing"

// _TESTS：借鉴 yt-dlp extractor 的 _TESTS 表——每条规则配可复现的 URL 与期望 id/kind，
// 纯离线、不发网络请求。用例与 docs/CAPABILITY.md 的 7 源链接形态表一一对应。
type testCase struct {
	name   string
	input  string
	source string
	id     string
	kind   Kind
	ok     bool
}

var tests = []testCase{
	// ---- bilibili ----
	{"bili_bvid", "https://www.bilibili.com/video/BV1xx411c7mD", "bilibili", "BV1xx411c7mD", KindPlaylist, true},
	{"bili_medialist", "分享：https://www.bilibili.com/medialist/detail/ml123456 收好", "bilibili", "123456", KindPlaylist, true},
	{"bili_fid", "https://space.bilibili.com/12345/favlist?fid=98765", "bilibili", "98765", KindPlaylist, true},
	// ---- netease ----
	{"netease_fragment", "https://music.163.com/#/playlist?id=123456", "netease", "123456", KindPlaylist, true},
	{"netease_path", "https://music.163.com/playlist/654321", "netease", "654321", KindPlaylist, true},
	// ---- qq ----
	{"qq_path", "https://y.qq.com/n/ryqq/playlist/7788", "qq", "7788", KindPlaylist, true},
	{"qq_query", "https://y.qq.com/n/ryqq/playlist?id=9911", "qq", "9911", KindPlaylist, true},
	// ---- kugou ----
	{"kugou_single", "https://www.kugou.com/yy/special/single/546903.html", "kugou", "546903", KindPlaylist, true},
	{"kugou_gcid", "https://www.kugou.com/songlist/gcid_ABC123", "kugou", "gcid_ABC123", KindPlaylist, true},
	// ---- kuwo ----
	{"kuwo", "http://www.kuwo.cn/playlist_detail/1082685103", "kuwo", "1082685103", KindPlaylist, true},
	// ---- migu ----
	{"migu_fragment", "https://music.migu.cn/v5/#/playlist?playlistId=600001&playlistType=ordinary", "migu", "600001", KindPlaylist, true},
	{"migu_path", "https://music.migu.cn/v3/music/playlist/600002", "migu", "600002", KindPlaylist, true},
	// ---- joox ----
	{"joox_path", "https://www.joox.com/hk/playlist/PLXYZ", "joox", "PLXYZ", KindPlaylist, true},
	{"joox_query", "https://www.joox.com/sg/playlist?id=JX9988", "joox", "JX9988", KindPlaylist, true},
	// ---- 不冒充成功的用例 ----
	{"bare_id_ambiguous", "123456", "", "123456", KindPlaylist, false},
	{"song_link_rejected", "https://music.163.com/#/song?id=123456", "", "", KindSong, false},
	{"album_link_rejected", "https://music.163.com/#/album?id=999", "", "", KindAlbum, false},
	{"unknown_host_rejected", "https://example.com/playlist/1", "", "", KindUnknown, false},
}

func TestExtractors(t *testing.T) {
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			m, reason := Detect(tc.input)
			if tc.ok {
				if reason != "" {
					t.Fatalf("Detect(%q) reason=%q, want success", tc.input, reason)
				}
				if m.Source != tc.source || m.ID != tc.id || m.Kind != tc.kind {
					t.Fatalf("Detect(%q) = {%s %s %s}, want {%s %s %s}",
						tc.input, m.Source, m.ID, m.Kind, tc.source, tc.id, tc.kind)
				}
				if m.MatchedBy == "" || m.Original == "" {
					t.Fatalf("Detect(%q) missing matchedBy/original", tc.input)
				}
				return
			}
			if reason == "" {
				t.Fatalf("Detect(%q) unexpectedly succeeded with %+v", tc.input, m)
			}
			if m.Kind != tc.kind {
				t.Fatalf("Detect(%q) kind=%s, want %s", tc.input, m.Kind, tc.kind)
			}
		})
	}
}

func TestSevenSourcesAndOrder(t *testing.T) {
	want := []string{"bilibili", "netease", "qq", "kugou", "kuwo", "migu", "joox"}
	got := Sources()
	if len(got) != 7 {
		t.Fatalf("Sources() len=%d, want 7", len(got))
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("Sources()[%d]=%s, want %s", i, got[i], want[i])
		}
		if _, ok := RuleFor(want[i]); !ok {
			t.Fatalf("RuleFor(%s) missing", want[i])
		}
	}
	for _, r := range Rules {
		if r.Evidence == "" || len(r.Patterns) == 0 || len(r.HostHints) == 0 || r.Canonical == nil {
			t.Fatalf("rule %s incomplete (evidence/patterns/hosts/canonical)", r.Source)
		}
	}
}

func TestHostMatchesIsSuffixAware(t *testing.T) {
	if !HostMatches("music.163.com", []string{"163.com"}) {
		t.Fatal("subdomain should match")
	}
	if HostMatches("163.com.evil.example", []string{"163.com"}) {
		t.Fatal("lookalike domain must not match")
	}
	if HostMatches("", []string{"163.com"}) {
		t.Fatal("empty host must not match")
	}
}

func TestCandidatesCoverFragmentSPA(t *testing.T) {
	got := Candidates("https://music.163.com/#/playlist?id=123456")
	if len(got) < 2 {
		t.Fatalf("fragment SPA link should yield >=2 candidates, got %v", got)
	}
	found := false
	for _, c := range got {
		if c == "/playlist?id=123456" {
			found = true
		}
	}
	if !found {
		t.Fatalf("fragment candidate missing: %v", got)
	}
}

func TestWithSourceResolvesBareID(t *testing.T) {
	m, reason := Detect("123456")
	if reason == "" || m.Source != "" {
		t.Fatalf("bare id should stay ambiguous: %+v %q", m, reason)
	}
	got, why := WithSource(m, "migu")
	if why != "" || got.Source != "migu" || got.ID != "123456" || got.Canonical == "" {
		t.Fatalf("WithSource = %+v, %q", got, why)
	}
	if _, why := WithSource(m, "kuwo"); why == "" {
		t.Fatal("kuwo does not accept bare id, should be rejected")
	}
}

func TestCanonicalNeverFabricatesKugouGcid(t *testing.T) {
	r, _ := RuleFor("kugou")
	if r.Canonical("gcid_ABC123") != "" {
		t.Fatal("upstream GetOriginalLink has no canonical for gcid_, must stay empty")
	}
}
