// 本文件从 go-music-dl/core/audio_quality.go 拆出，只保留与「音质阶梯回退」
// 有关的纯逻辑；去掉了 CookieManager / Web 设置 / 缓存 / 并发探测。
// 档位表改由本包 ChoicesFor 提供，不复制任何音源内部的档位定义。
package registry

import (
	"fmt"
	"strings"

	"github.com/guohuiyuan/music-lib/model"
)

// neteaseImmersiveOnlyQualities 可返回 Audio Vivid (MP4/av3a) 流，自动回退时
// 放到常规可播放档位之后（与上游同名变量语义一致）。
var neteaseImmersiveOnlyQualities = map[model.AudioQuality]bool{
	model.AudioQualityVivid: true,
	model.AudioQualityAtmos: true,
}

// ResolveSongAudioQuality：单曲 Extra["quality"] 覆盖 > 显式请求 > auto。
// 上游还有「Web 设置里的源默认档位」，sidecar 无设置层，故回落 auto。
func ResolveSongAudioQuality(song *model.Song, requestedQuality string) string {
	if song != nil && song.Extra != nil {
		if override := strings.TrimSpace(song.Extra["quality"]); override != "" {
			return override
		}
	}
	return strings.TrimSpace(requestedQuality)
}

func neteaseAutoFallbackOrder(song *model.Song, choices []model.AudioQualityOption) []model.AudioQuality {
	level := strings.TrimSpace(song.Extra["netease_level"])
	if level == "" {
		level = strings.TrimSpace(song.Extra["level"])
	}
	switch strings.ToLower(level) {
	case "standard", "higher", "exhigh", "lossless", "hires", "dolby", "vivid", "sky", "jyeffect", "jymaster":
		return []model.AudioQuality{model.AudioQualityAuto}
	}
	order := make([]model.AudioQuality, 0, len(choices))
	for _, option := range choices {
		if !neteaseImmersiveOnlyQualities[option.Value] {
			order = append(order, option.Value)
		}
	}
	return append(order, model.AudioQualityAuto)
}

func preferCompatibleFallbackQualities(source string, order []model.AudioQuality) []model.AudioQuality {
	if len(order) < 2 || !strings.EqualFold(strings.TrimSpace(source), "netease") {
		return order
	}
	playable := make([]model.AudioQuality, 0, len(order)-1)
	immersive := make([]model.AudioQuality, 0, 2)
	for _, quality := range order[1:] {
		if neteaseImmersiveOnlyQualities[quality] {
			immersive = append(immersive, quality)
			continue
		}
		playable = append(playable, quality)
	}
	if len(immersive) == 0 {
		return order
	}
	preferred := make([]model.AudioQuality, 0, len(order))
	preferred = append(preferred, order[0])
	preferred = append(preferred, playable...)
	preferred = append(preferred, immersive...)
	return preferred
}

// AudioQualityFallbackOrder 返回从请求档位向下的尝试顺序。
func AudioQualityFallbackOrder(song *model.Song, requestedQuality string) ([]model.AudioQuality, error) {
	quality := ResolveSongAudioQuality(song, requestedQuality)
	normalized, ok := model.NormalizeAudioQuality(quality)
	if !ok {
		return nil, fmt.Errorf("unsupported audio quality: %s", quality)
	}
	isNetease := song != nil && strings.EqualFold(strings.TrimSpace(song.Source), "netease")
	if normalized == model.AudioQualityAuto && !isNetease {
		return []model.AudioQuality{model.AudioQualityAuto}, nil
	}
	if song == nil {
		return nil, fmt.Errorf("song is nil")
	}
	choices, ok := ChoicesFor(song.Source)
	if !ok || len(choices) == 0 {
		return nil, fmt.Errorf("audio quality choices are unavailable for source %s", song.Source)
	}
	if normalized == model.AudioQualityAuto {
		return neteaseAutoFallbackOrder(song, choices), nil
	}
	for index, option := range choices {
		if option.Value != normalized {
			continue
		}
		order := make([]model.AudioQuality, 0, len(choices)-index)
		for _, fallback := range choices[index:] {
			order = append(order, fallback.Value)
		}
		return preferCompatibleFallbackQualities(song.Source, order), nil
	}
	return nil, fmt.Errorf("audio quality %s is not supported by source %s", normalized, song.Source)
}

func resolveWithQualityFallback[T any](
	song *model.Song,
	requestedQuality string,
	resolve func(string) (T, error),
	valid func(T) bool,
) (T, error) {
	var zero T
	order, err := AudioQualityFallbackOrder(song, requestedQuality)
	if err != nil {
		return zero, err
	}
	var lastErr error
	for _, quality := range order {
		value, resolveErr := resolve(string(quality))
		if resolveErr == nil && valid(value) {
			return value, nil
		}
		if resolveErr != nil {
			lastErr = resolveErr
		} else {
			lastErr = fmt.Errorf("source returned an empty result for quality %s", quality)
		}
	}
	if lastErr == nil {
		lastErr = fmt.Errorf("no playable quality was found")
	}
	return zero, fmt.Errorf("audio unavailable from quality %s downward: %w", order[0], lastErr)
}

// DownloadURLWithQualityFallback 与上游 downloadURLWithQualityFallback 等价。
func DownloadURLWithQualityFallback(provider Client, song *model.Song, requestedQuality string) (string, error) {
	return resolveWithQualityFallback(
		song,
		requestedQuality,
		func(quality string) (string, error) {
			return provider.GetDownloadURLWithQuality(song, quality)
		},
		func(downloadURL string) bool { return strings.TrimSpace(downloadURL) != "" },
	)
}

// QualityOptionFor 从档位表按规范化档位查 ext / bitrate；这是查表推导值，
// 不是音源服务端返回的元数据（契约文档已注明）。
func QualityOptionFor(source string, quality string) (model.AudioQualityOption, bool) {
	choices, ok := ChoicesFor(source)
	if !ok {
		return model.AudioQualityOption{}, false
	}
	normalized, ok := model.NormalizeAudioQuality(quality)
	if !ok || normalized == model.AudioQualityAuto {
		return model.AudioQualityOption{}, false
	}
	for _, option := range choices {
		if option.Value == normalized {
			return option, true
		}
	}
	return model.AudioQualityOption{}, false
}
