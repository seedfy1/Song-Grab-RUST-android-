# S2-GO · Go 源码回交包（执行端 → 产出端）

用途：解除 v2 的「Go 源码 / go.mod / go.sum / 模块代理」单点阻塞。本包只含**源码**，
不含任何编译产物、不改基线、不写业务逻辑。

## 结构

```
sidecar/                      # music-dl-sidecar 的 Go 源码（21 文件，来自 go_baseline.json 的 files）
  go.mod  go.sum
  cmd/music-dl-sidecar/{main,commands,search_server}.go
  cmd/playlist-link/main.go
  internal/contract/{contract.go,contract_test.go,exit_codes.json}
  internal/linkrules/{detect.go,rules.go,rules_test.go}
  internal/registry/{registry.go,quality.go}
  docs/*.md  README.md  tests/test_sidecar_static.py
music-lib/                    # github.com/guohuiyuan/music-lib 完整源码（220 文件）
  go.mod  go.sum  LICENSE
  bilibili/ joox/ kugou/ kuwo/ migu/ netease/ qq/ lyrics/ model/ provider/ utils/
  apple/ crypto/ fivesing/ jamendo/ qianqian/ soda/ spotify/ ...
golang.org-x-text-v0.39.0.zip # 唯一间接依赖（music-lib go.mod require golang.org/x/text v0.39.0）
MANIFEST.sha256               # 包内所有文件逐个 sha256
VERIFY.txt                    # 完整性校验结果（见下）
```

## 校验（已在本机跑过，见 VERIFY.txt）
- sidecar 21 文件 sha256 与 `go_baseline.json` 的 `digests` **21/21 一致**
- music-lib 模块 zip dirhash `h1:KLnAK7mRAq+qNNTFu/zYrSVZIZvY6wM1rQ/cTRXnqgw=` **== sidecar/go.sum 的条目**
- x/text 模块 zip dirhash `h1:UbZz4pLOvn600D6Oh6GGEI6VAmndrEBLv8/6BEXzyus=` **== sidecar/go.sum 的条目**
- `/tmp/goml`(之前手工移植用的 qq/lyrics 子集) 与 `music-lib/` 同文件 cmp 一致

## 如何落进 v2 源码包（两种，任选）
### 方案 A：vendor（推荐，离线可编）
```bash
# 在 sidecar/ 目录：
# 1) 解开 x/text 到 ../x-text/
mkdir -p ../x-text && unzip -q ../golang.org-x-text-v0.39.0.zip -d ../x-text
# 2) 给 sidecar 加 replace 指向本地源码（仅构建用，不改业务代码）
#    go.mod:
#      replace github.com/guohuiyuan/music-lib => ../music-lib
#      replace golang.org/x/text => ../x-text/golang.org/x/text@v0.39.0
# 3) 生成 vendor（在有 go 的机器上做一次）：
go mod vendor
# 4) 之后 CI 可离线：
GOFLAGS=-mod=vendor GOPROXY=off go build ./cmd/music-dl-sidecar
```
### 方案 B：直接进 v2 包内 `third_party/`
把 `sidecar/` 作为 `go-src/`、`music-lib/` 作为 `go-src/music-lib/`，用 `replace` + `-mod=mod` 构建，
CI 再执行一次 `go mod vendor` 落 `vendor/`（需一次网络能到 proxy 或直接用本包 x/text zip）。
> v2 runner 若网络不可达代理，请走方案 A 的 `GOFLAGS=-mod=vendor GOPROXY=off`，依赖已全在包内。

## 事实核对（buildinfo vs 源码）
| 项 | 值 |
|---|---|
| Go 版本（基线二进制 buildinfo） | go1.27.5（本包 `go.mod` 声明 `go 1.25.1`，music-lib 声明 `go 1.25.0`） |
| 上游 commit | `cd52402dbd15`（music-lib `v1.1.3-0.20261223113343-cd52402dbd15`） |
| 许可证 | music-lib `LICENSE` = AGPL-3.0；sidecar 无单独 LICENSE（整合包 MIT） |
| 基线构建设置 | `GOOS=windows GOARCH=amd64 CGO_ENABLED=0 -buildmode=exe`（纯 Go） |
| v2 首选 | `CGO_ENABLED=0 GOOS=android GOARCH=arm64 go build ./cmd/music-dl-sidecar`；失败再按工单用 NDK clang + CGO |
| 注意 | 源码里 7 源是 `bilibili/joox/kugou/kuwo/migu/netease/qq`；`registry.go` 还引 `provider`、`model`；`lyrics` 为 qq 内部依赖 |

## 本包 sha256
见 `MANIFEST.sha256`（自身 sha256 在交付时随工单记录）。
