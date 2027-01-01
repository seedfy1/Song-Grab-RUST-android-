package contract

import "testing"

func TestSanitizeMasksOnlyCredentialValues(t *testing.T) {
	cases := []struct{ in, want string }{
		{"cookie=abc123", "cookie=***"},
		{"url?token=xyz&a=1", "url?token=***&a=1"},
		{`{"token":"abc"}`, `{"token":"***"}`},
		{`"secret": "xyz"`, `"secret": "***"`},
		{"name=abc123 duration=1.0", "name=abc123 duration=1.0"},
		{"no cookie here", "no cookie here"},
		{"quality_unavailable: audio unavailable from quality auto downward", "quality_unavailable: audio unavailable from quality auto downward"},
	}
	for _, c := range cases {
		if got := Sanitize(c.in); got != c.want {
			t.Errorf("Sanitize(%q) = %q, want %q", c.in, got, c.want)
		}
	}
}

func TestErrSanitizesMessageAndKeepsCode(t *testing.T) {
	env := Err("download", "qq", CodeQuality, "cookie=SECRET123 unavailable", ExitQuality)
	if env.OK || env.Error == nil || env.Error.Code != CodeQuality || env.Error.Exit != ExitQuality {
		t.Fatalf("unexpected envelope: %+v", env)
	}
	if env.Error.Message != "cookie=*** unavailable" {
		t.Fatalf("message = %q, want field-level redaction", env.Error.Message)
	}
}

func TestClassifyBusinessNonZeroCodes(t *testing.T) {
	cases := []struct {
		msg      string
		wantCode string
		wantExit int
	}{
		{`api error: 请求被拦截 (code -412)`, CodeRestricted, ExitRestricted},
		{`api error: 参数错误 (code 100001)`, CodeGeneric, ExitGeneric},
		{`migu api error: 无权限 (code 460)`, CodeRestricted, ExitRestricted},
		{`audio unavailable from quality auto downward: kugou song info unavailable, errcode=0`, CodeQuality, ExitQuality},
	}
	for _, c := range cases {
		code, exit := Classify(errorString(c.msg))
		if code != c.wantCode || exit != c.wantExit {
			t.Errorf("Classify(%q) = (%s, %d), want (%s, %d)", c.msg, code, exit, c.wantCode, c.wantExit)
		}
	}
}

type errorString string

func (e errorString) Error() string { return string(e) }
