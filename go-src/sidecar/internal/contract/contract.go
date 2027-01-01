// Package contract 定义 sidecar 的 stdio 输出信封与退出码。
package contract

import (
	"encoding/json"
	"os"
	"strings"
)

const ProtocolVersion = 1

// 退出码与旧 netease-cli (go exitCodeFor) 对齐，并扩展 unsupported。
const (
	ExitOK           = 0
	ExitUsage        = 2 // 参数/用法错误
	ExitGeneric      = 3 // 通用业务或网络错误
	ExitQuality      = 4 // 音质不可用/不支持
	ExitRestricted   = 5 // 需要登录、VIP 或版权限制
	ExitUnsupported  = 6 // 该音源未实现此能力（新增）
)

const (
	CodeUsage       = "usage"
	CodeGeneric     = "generic"
	CodeQuality     = "quality_unavailable"
	CodeRestricted  = "restricted"
	CodeUnsupported = "unsupported"
)

type ErrorDetail struct {
	Code    string `json:"code"`
	Message string `json:"message"`
	Exit    int    `json:"exit"`
}

type Envelope struct {
	OK      bool         `json:"ok"`
	Command string       `json:"command"`
	Source  string       `json:"source,omitempty"`
	Data    interface{}  `json:"data"`
	Error   *ErrorDetail `json:"error"`
}

// Write 把唯一一行 JSON 写到 stdout；stderr 只用于诊断日志，不参与业务解析。
func Write(env Envelope) {
	_ = json.NewEncoder(os.Stdout).Encode(env)
}

func Ok(command, source string, data interface{}) Envelope {
	return Envelope{OK: true, Command: command, Source: source, Data: data}
}

func Err(command, source string, code, message string, exit int) Envelope {
	return Envelope{
		OK: false, Command: command, Source: source,
		Data: nil,
		Error: &ErrorDetail{Code: code, Message: Sanitize(message), Exit: exit},
	}
}

// Sanitize 按字段遮罩凭证值（cookie/token/secret/password），保留错误码、阶段与状态码。
// 与 Rust l0/mask.rs::mask_log 同口径，避免整条错误文本被替换成 *** 而失去可诊断性。
func Sanitize(input string) string {
	var out strings.Builder
	out.Grow(len(input))
	rest := input
	for {
		loweredRest := strings.ToLower(rest)
		start := -1
		keyLen := 0
		for _, key := range []string{"cookie", "token", "secret", "password"} {
			if pos := strings.Index(loweredRest, key); pos >= 0 && (start < 0 || pos < start) {
				start = pos
				keyLen = len(key)
			}
		}
		if start < 0 {
			out.WriteString(rest)
			break
		}
		out.WriteString(rest[:start+keyLen])
		after := rest[start+keyLen:]
		sepLen := 0
		for sepLen < len(after) && strings.ContainsRune("=: \"'", rune(after[sepLen])) {
			sepLen++
		}
		sep := after[:sepLen]
		out.WriteString(sep)
		if !strings.Contains(sep, "=") && !strings.Contains(sep, ":") {
			rest = after[sepLen:]
			continue
		}
		end := sepLen
		for end < len(after) && !strings.ContainsRune(" \t\n\r,;\"')]}&?", rune(after[end])) {
			end++
		}
		if end > sepLen {
			out.WriteString("***")
		}
		rest = after[end:]
	}
	return out.String()
}

// 业务非零码（即使 HTTP 200 出现也属明确失败）：
// -412 IP 风控、-352 UA/WBI 不合法、-799 请求频繁、-460/460 版权或 VIP 限制。
var restrictedBusinessCodes = []string{"-412", "-352", "-799", "-460", "460"}

func hasRestrictedBusinessCode(lower string) bool {
	for _, code := range restrictedBusinessCodes {
		for _, prefix := range []string{"code ", "code=", "code:", `"code":`} {
			if strings.Contains(lower, prefix+code) {
				return true
			}
		}
	}
	return false
}

// Classify 对齐上游 go-music-dl/core/netease_resolve.go 的 go_exit_code_for 关键词口径：
// quality + unavailable/unsupported → 4；业务非零码 / vip/login/copyright → 5；其余 3。
func Classify(err error) (string, int) {
	lower := strings.ToLower(err.Error())
	if strings.Contains(lower, "quality") &&
		(strings.Contains(lower, "unavailable") || strings.Contains(lower, "unsupported")) {
		return CodeQuality, ExitQuality
	}
	if hasRestrictedBusinessCode(lower) || strings.Contains(lower, "vip") ||
		strings.Contains(lower, "login") || strings.Contains(lower, "copyright") {
		return CodeRestricted, ExitRestricted
	}
	return CodeGeneric, ExitGeneric
}
