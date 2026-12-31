# 肥鱼音乐 · NSIS 安装包设计（汉化 / 云母 Mica / 联网工具与虚拟环境）

> 基准：`肥鱼音乐_7源_交叉修复_构建版_20261226.zip`（123 文件，`efc6e82e…fb1`），`tauri.conf.json` 当前 `bundle.targets = "nsis"`、`bundle.windows` 段缺省。
> 本轮**只出设计稿与可验证脚本，不改产品包内任何文件**。产物目录 `nsis_design/`，按 `src-tauri/` 相对路径组织。

## 0. 结论与设计边界

保留 NSIS、**不换 WiX、不加 updater、不替换 Tauri 官方 installer.nsi 模板**。理由沿用前两轮判定：`installMode=currentUser` 落在 `%LOCALAPPDATA%` 免管理员且用户可写，正好匹配内嵌 sidecar 的运行期自释放；Tauri updater 要求 Rust ≥ 1.90（本包 1.89）、签名密钥与 CI 均不具备。

三条要求的落地方式：

| 要求 | 落地 |
|---|---|
| 汉化 | `bundle.windows.nsis.languages: ["SimpChinese"]` + 官方 27 键中文 `customLanguageFiles` + 中文开始菜单/图标/位图 |
| 材质对齐云母 Mica | 位图与 `MUI_BGCOLOR/TEXTCOLOR` 取 `main.js` 的 `MICA_CSS` token；Win11 22621+ 用 DWM `DWMSBT_MAINWINDOW` 系统材质；旧系统静默回落 |
| 联网下载工具 + 虚拟环境 | 主通道用官方 `webviewInstallMode.downloadBootstrapper`（联网下载 WebView2 引导程序）；可选通道用 `installerHooks` + NSIS 自带 `nsExec.dll` 调系统 `curl.exe`（https 白名单）下载工具、用系统 Python 建用户级 venv；失败不阻断安装 |

**为什么用 hooks 不用 template**：官方 `installerHooks` 支持 `NSIS_HOOK_PREINSTALL/POSTINSTALL/PREUNINSTALL/POSTUNINSTALL`，通过 `!include` 注入渲染后的脚本；`template` 会**完全替换**官方模板，升级 CLI 时必须对照新基线重放差异，维护成本高。社区实践（persona、StartPoint CN Launcher）都把"换模板"列为最后手段并记录模板维护纪律。本设计零模板替换。

## 1. 权威资料与本设计的对应

| 来源 | 用到哪里 |
|---|---|
| Tauri 官方《Windows 安装程序》：自定义模板、4 个 hooks、Linux 上 NSIS 需补 Stubs/Plugins | 选 hooks 不选 template；验证环境搭建 |
| `docs.rs` `NsisConfig` / `NsisSettings` 字段表 | 配置字段清单，全部 camelCase |
| Tauri PR #6867 / 修复 #16555 | `customLanguageFiles` 是 camelCase，`NsisConfig` 为 `rename_all="camelCase"` + `deny_unknown_fields`，snake_case 会被拒 |
| Tauri 官方 `English.nsh`（27 个 LangString） | 中文语言文件的键集合 |
| Tauri 2.10.4 修复 `choowHowToInstall`→`chooseHowToInstall` | 中文文件新旧拼写都提供 |
| NSIS MUI2 官方文档 | 位图尺寸 150×57 / 164×314、`MUI_BGCOLOR`/`MUI_TEXTCOLOR`、`MUI_CUSTOMFUNCTION_GUIINIT` |
| NSIS 官方 `SimpChinese.nsh` / `languages.nsi` | 中文界面标准串与 `${LANG_SIMPCHINESE}` |
| Microsoft `DWM_SYSTEMBACKDROP_TYPE`（Win11 22621+，`DWMSBT_MAINWINDOW`=Mica） | DWM 材质主路径 |
| Windows Mica 设计文档（不透明、壁纸采样一次、失活回落中性色） | 位图为不透明基层、不做实时模糊 |
| 社区 Mica 实现（`DWMWA_SYSTEMBACKDROP_TYPE=38`、`DWMWA_MICA_EFFECT=1029` 回落） | `System::Call` 常量与 fallback |
| Tauri `WebviewInstallMode` 枚举 | `downloadBootstrapper` / `embedBootstrapper` 取舍 |
| NSIS `NSISdl`（仅 HTTP）与 `nsExec.dll`（NSIS 自带、可执行外部程序） | 可选工具下载选型：`nsExec` + 系统 `curl.exe --proto "=https"`，零第三方 dll |
| NSIS 自带 `Contrib/nsExec/nsExec.txt`（`ExecToStack` 压入「返回码 + 输出」，`/TIMEOUT=x`） | 双 `Pop` 栈平衡与输出超时兜底 |
| curl 官方 `proto-redir.md` / `CURLOPT_REDIR_PROTOCOLS`（默认重定向允许 HTTP/HTTPS/FTP/FTPS 四者，7.65.2 起） | `--proto-redir "=https"` 与 `--max-redirs`：`--proto` 管不到 `-L` 跟随后的协议 |
| MUI2 官方 `MUI_FINISHPAGE_LINK_LOCATION`（可为网站或文件，含空格路径无需引号） | 完成页链接改指 `$INSTDIR\licenses`，消除中文文案的假承诺 |
| NSIS 自带 `Include/LogicLib.nsh`（`>=` 映射 `IntCmp`） | `CurrentBuild >= 22621` 数字比较、读不到注册表按 0 回落 |
| 社区自定义模板维护经验（UTF-8 无 BOM、CLI 升级对照基线） | 中文文件与 hooks 编码约束 |

## 2. 汉化

`tauri.windows.conf.json` 给出可合并的 `bundle` 段（**只合并 bundle，保留现有 productName/version/app**）：

- `languages: ["SimpChinese"]`、`displayLanguageSelector: false`：默认 OS 语言，非中文系统回落首个语言仍是中文；多语言安装器本身是单一 exe 含所有选定翻译。
- `customLanguageFiles: {"SimpChinese": "nsis\\SimpChinese.nsh"}`（与 `tauri.windows.conf.json` 的反斜杠写法一致）：键必须是有效 NSIS 语言且在 `languages` 数组内。文件为 **UTF-8 无 BOM**（Tauri 会给生成文件补 BOM，源文件不要自带）。
- `startMenuFolder: "肥鱼音乐"`、`installerIcon: "icons/icon.ico"`：图标已含 16/32/48/64/128/256 六层。
- `nsis/SimpChinese.nsh` 逐条翻译官方 27 键，`LangString` 语言 ID 用 `0`（= 最后加载语言，与官方模板 `LangString choowHowToInstall 0 ""` 同构），并额外提供 `chooseHowToInstall` 新拼写与 `choowHowToInstall` 旧拼写，跨 CLI 版本都不空标题。
- 中文界面其余部分由 NSIS 官方 `SimpChinese.nlf`/`SimpChinese.nsh` 提供（`!insertmacro MUI_LANGUAGE "SimpChinese"`），无需自己翻译按钮。

## 3. 材质对齐「云母 Mica」

包内事实源是 `src/main.js:1794-1822` 的 `MICA_CSS`：浅色 `--mica-base:#EEF3F9`、`--mica-base-alt:#DCE8F5`、`--mica-neutral:#F3F3F3`；深色 `--mica-base:#2A3342`、`--mica-base-alt:#3A4A60`。设计取值：

| 元素 | 取值 | 依据 |
|---|---|---|
| `MUI_BGCOLOR` | `EEF3F9` | `--mica-base` |
| `MUI_TEXTCOLOR` | `1B2029` | 棱光档浅色文本（深色字，保证浅底对比） |
| `mica-header.bmp` 150×57 | `EEF3F9→DCE8F5` 垂直渐变 + 极轻噪点 + 底部亮线 | `--mica-base/-alt`、`--acrylic-noise` |
| `mica-sidebar.bmp` 164×314 | 同上，纵向比例适配 | MUI2 官方推荐尺寸 |
| 系统材质 | `DwmSetWindowAttribute(hwnd, 38, &2, 4)` | `DWMWA_SYSTEMBACKDROP_TYPE=38`、`DWMSBT_MAINWINDOW=2`（Mica） |
| 门槛 / 回落 | `CurrentBuild >= 22621`；否则 `1029`/1 | Win11 22H2 起支持；旧版用 `DWMWA_MICA_EFFECT` |

实现分两层：

1. **配置层**：`headerImage`/`sidebarImage` 两张 BMP 让向导页的静态部分与云母档同色；正式构建时 `MUI_BGCOLOR/TEXTCOLOR` 若要精确写入，需要自定义模板（编译期 `!define` 必须在 `MUI_LANGUAGE` 之前），本设计不替换模板，故在 `installer-preview.nsi` 里给出这组定义作为**可选增强片段**，不进主配置。
2. **运行时层**：`installer-hooks.nsh` 的 `ApplyMicaBackdrop` 在 `NSIS_HOOK_PREINSTALL` 里对 `$HWNDPARENT` 调用 DWM；`MUI_CUSTOMFUNCTION_GUIINIT` 版本在预览稿中给出（更贴近"窗口创建时应用"的社区经验）。Mica 是不透明材质、壁纸只采样一次，与位图的静态渐变思路一致；NSIS 安装器是 Win32 对话框，材质作用范围由 DWM 决定，**真机观感属信息不足**。

   **时机要说清，别把两层混为一谈**：正式交付走 `installerHooks` + Tauri 官方模板，`NSIS_HOOK_PREINSTALL` 在复制文件/写注册表/建快捷方式之前执行，因此欢迎页、目录页、组件页**没有系统 Mica**，靠位图与 `MUI_BGCOLOR` 一类静态配色对齐；系统 Mica 从安装页（PREINSTALL 之后）起生效。预览稿因自定义了 `MUI_CUSTOMFUNCTION_GUIINIT`，可覆盖全向导，但它是语法验证稿、不进正式交付。要让正式交付也全程生效，只能换自定义模板或在模板里补 GUIInit 钩子——本设计不做，且**不声称已做**。

明暗：系统 Mica 自动跟随系统主题；NSIS 位图/`MUI_BGCOLOR` 是编译期静态值，不能自动跟随。因此位图只用浅色云母档且与默认白底接近，深色系统下由 DWM 材质接管窗口底色；若要求深色位图，需生成第二套并在 GUIInit 按 `AppsUseLightTheme` 切换（**未实现，列为可选增强**）。

## 4. 联网下载工具与虚拟环境

**主通道（官方、零插件）**：`windows.webviewInstallMode = {"type":"downloadBootstrapper","silent":true}`。Tauri 的 NSIS 模板自带 WebView2 引导程序下载与安装，中文提示由 `SimpChinese.nsh` 的 `webview2Downloading/Success/Error` 等键提供。这是"安装包联网下载工具"的官方形态；若目标机可能断网，可换 `embedBootstrapper`（+1.8MB，仍要联网）或 `offlineInstaller`（+127MB，完全离线）。

**可选通道（hooks）**：`NSIS_HOOK_POSTINSTALL` 的 `OptionalToolsAndVenv`：
- 显式开启：`SONGGRAB_INSTALL_TOOLS=1`；工具地址由 `SONGGRAB_TOOL_URL` 提供且**只接受 `https://` 前缀**；
- 用 NSIS 自带 `nsExec::ExecToStack /TIMEOUT=...` 调系统 `curl.exe --proto "=https" --proto-redir "=https" --tlsv1.2 --max-redirs 5 --connect-timeout 15 -fsSL --max-time 60`（NSISdl 只支持 HTTP，系统 curl 支持 https 与代理）下载到 `%LOCALAPPDATA%\SongGrab\runtime\tool.bin`；
- 用系统 `python -m venv` 在 `%LOCALAPPDATA%\SongGrab\runtime\venv` 搭用户级虚拟环境，对应包内 6 套 Python 静态断言脚本的运行环境；
- 任一环节失败仅中文 `DetailPrint` 提示并跳过，**不中止安装**。

**运行时严谨性（本轮优化，均有官方依据）**：
- `--proto` 只管初始 URL；`-L` 跟随重定向时 curl 默认允许 HTTP/HTTPS/FTP/FTPS（`CURLOPT_REDIR_PROTOCOLS` 默认值，7.65.2 起），故单独加 `--proto-redir "=https"` 防协议降级，并用 `--max-redirs 5` 限跳转层数。
- `nsExec::ExecToStack` 依次压入「返回码」与「输出文本」，两处调用都补了第二个 `Pop` 做栈平衡；`/TIMEOUT` 是等待输出的兜底（`curl -s` 无输出），与 `--max-time` 配合避免安装器被卡住。
- 返回值统一按字符串 `"0"` 判定；nsExec 的 `"error"`/`"timeout"` 都会走跳过分支。
- `SONGGRAB_TOOL_URL` 来自本机环境变量而非网络输入，nsExec 直接 `CreateProcess`、不经 `cmd.exe`，URL 与输出路径均已双引号包裹；仍要求调用方给出不含引号/空格/换行的干净 URL。

**刻意不做"任意 URL 下载并执行"**：下载与执行分离，白名单 + 显式开关 + https，避免把安装器变成通用下载器。工具内容、签名校验、解压执行逻辑不在本设计范围，属**信息不足**；若真要扩展工具集，应改为固定清单 + 哈希校验。

**前置依赖**：零第三方插件——`nsExec.dll` / `System.dll` 均为 NSIS 自带，https 下载用系统 `curl.exe`（Windows 10 1803+ 自带），Python venv 用系统 `python`；任一缺失时可选通道只中文 `DetailPrint` 提示并跳过，**不中止安装**。Windows NSIS 3.13 上预览稿的位图与头文件路径必须用反斜杠（`nsis\...`），正斜杠会编译失败；Tauri 生成脚本会自动转成绝对路径。Tauri 配置中的资源路径以 `src-tauri/` 为解析基准，合并时 `tauri.windows.conf.json` 同样用 `nsis\...` 反斜杠。

**本轮实际搭建的验证环境**（对应"可联网下载任何工具并搭建虚拟环境"的授权）：从 `codeload.github.com` 下载 NSIS 3.11 源码与 SCons 4.8.1 源码，用 Python venv + `PYTHONPATH` 跑 SCons 编译出 Linux 原生 `makensis`，对预览稿做真实语法编译验证。未使用来路不明的二进制。

## 5. 落地步骤（不执行）

1. 把 `nsis/` 下 4 个文件 + 2 张 BMP 复制到 `src-tauri/nsis/`。根目录 `mica-tokens.json` 是配色事实源、供位图脚本与断言复现，**不是 Tauri 构建输入**，可留在源码仓不进 `src-tauri`。
2. 把 `tauri.windows.conf.json` 的 `bundle` 段合并进 `src-tauri/tauri.conf.json`（现 `bundle` 段只有 active/targets/icon，直接替换即可）。
3. 如需把许可文本与 AGPL 对应源码入口交给最终用户，在 `bundle.resources` 声明 `LICENSE-UPSTREAM-*` 与 `docs/BUILD.md`，或让 POSTINSTALL 复制到 `$INSTDIR\licenses`（hooks 已建目录、预览稿完成页链接已指向这里）；不落文件时该链接打开的是空目录，属预期而非断链。
4. Windows 上 `npm run tauri build -- --bundles nsis` 产出 `-setup.exe`；Linux 交叉编译需先按官方说明补齐 NSIS Stubs/Plugins。
5. 可选通道运行安装器时设 `SONGGRAB_INSTALL_TOOLS=1` 与 `SONGGRAB_TOOL_URL`（`https://` 前缀），不额外放 dll。

验收清单：安装器首屏为中文；Win11 22H2+ 窗口有系统 Mica；安装目录在 `%LOCALAPPDATA%`；卸载项在 HKCU；无 WebView2 的机器能联网下载引导程序；装完主程序可用、内嵌 sidecar 首次使用能释放；`/S` 静默安装不弹语言框；可选工具失败时安装仍成功。

## 6. 验证与信息不足

**已验证**：配置字段全在 `NsisConfig` 官方集合且无 snake_case；中文文件无 BOM、官方 27 键齐全、双拼写兼容；Mica 常量与 22621 门槛、token 事实源、位图尺寸/色域由静态断言锁住；用户本机（2026-12-28）NSIS 3.13 真编译预览稿 Exit 0、Tauri CLI 2.13.1 真构建 `-setup.exe` Exit 0；本轮优化后静态断言在沙盒全绿（见 `docs/验证记录.md` 与 `docs/优化说明.md`）。

**信息不足，不瞎编**：
- 本轮优化**未在 Windows NSIS 3.13 上重新编译**、未重新跑 `tauri build`；新引入的只是基础指令（`Pop`）与命令行字符串，语法层由静态断言与 NSIS 3.11 自带 `nsExec.txt`/`Include` 核对，编译期结论以你本机为准。用户上一版 Exit 0 的事实不因本轮文档表述而改变。
- 优化沙盒无 Windows 与 WebView2，**未产出 `-setup.exe`**、未真机运行、未目视 Mica/中文界面；`System::Call`/插件调用串是运行期解析，编译期不校验。
- 源码构建的 `makensis` 缺 NSIS Stubs（源码 zip 不含预编译 stub），编译可能止于"找不到 stub"；语法错误会先于该错误暴露，据此判定语法层结论。
- Tauri CLI 2.13.1 内置模板的语言键是否新增/改名未逐键比对（本设计基于官方 English.nsh 27 键 + 2.10.4 拼写修复）；升级 CLI 时应重新对照。
- `MUI_BGCOLOR/TEXTCOLOR` 精确配置需自定义模板，本设计只给预览稿片段；深色位图切换未实现。
- 系统 `curl.exe`、工具 URL 内容、Python 是否存在、虚拟环境实际用途均取决于部署环境。

## 7. 2026-12-28 本机补充验证（真实 Windows 环境，与上节历史沙盒结论并列）

**已验证**：本机 NSIS 3.13 真编译修复后预览稿 Exit0，产出 `肥鱼音乐_云母安装器预览.exe`（84912 B）；按第 5 节把修复后 `nsis/` 放入 `src-tauri/nsis/` 并用 `nsis\...` 配置，Tauri CLI 2.13.1 真构建 `SongGrab_1.0.5_x64-setup.exe`（11713936 B）Exit0。

**离线工具链依据**（Tauri 官方文档与 `tauri-bundler` v2.11.1 源码）：`NSIS_PATH` 指向本机 NSIS 目录可直接用其 `makensis.exe`，跳过 `nsis-3.13.zip` 下载；`prepare_ns_is_plugins` 在 `%LOCALAPPDATA%\tauri\NSIS-plugins\nsis_tauri_utils-0.6.1\Plugins` 校验 3 个 dll 的 sha256，命中则完全不下载 `nsis_tauri_utils.zip`。网络受限时可按 [Tauri Environment Variables](https://v2.tauri.app/reference/environment-variables/) 设 `TAURI_BUNDLER_TOOLS_GITHUB_MIRROR` / `TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE` 走镜像。资料：[Tauri Configuration](https://v2.tauri.app/reference/config/)、[tauri-bundler nsis/mod.rs](https://raw.githubusercontent.com/tauri-apps/tauri/tauri-bundler-v2.11.1/crates/tauri-bundler/src/bundle/windows/nsis/mod.rs)、[Issue #7338](https://github.com/tauri-apps/tauri/issues/7338)、[Issue #14855](https://github.com/tauri-apps/tauri/issues/14855)。

**信息不足，未执行**：按用户最新要求静默执行、不开窗、不拉起任何新窗口，故未运行安装器；运行期中文首屏、Win11 Mica、WebView2 下载、`/S` 静默安装、内嵌 sidecar 释放均未真机验收。
