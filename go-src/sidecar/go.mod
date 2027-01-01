module songgrab/music-dl-sidecar

go 1.25.1

// 只保留音源库：桌面程序的 web/TUI/数据库/播放器依赖一律不引入。
// 版本与上游 go-music-dl (main) 的 go.mod / go.sum 完全一致。
require github.com/guohuiyuan/music-lib v1.1.3-0.20261223113343-cd52402dbd15

require golang.org/x/text v0.39.0 // indirect

// S2-GO/v2 构建接线：本地 replace 直编，GOPROXY=off 完全离线，不经模块代理。
// 源码逐文件哈希与 go.sum 的 dirhash 由 scripts/gate.sh G6 复算对账。
replace github.com/guohuiyuan/music-lib => ../music-lib
replace golang.org/x/text => ../x-text/golang.org/x/text@v0.39.0
