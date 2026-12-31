; 肥鱼音乐 · NSIS 安装器中文（Tauri 自定义消息）
; 依据 tauri-bundler 官方 English.nsh 的 27 个 LangString 键逐条翻译。
; 编码：UTF-8 无 BOM（Tauri 会给生成的语言文件补 BOM，自定义源文件不要自带）。
; 语言 ID 用 0 =「最后加载的语言」，与官方 installer.nsi 模板中
;   LangString choowHowToInstall 0 "" 的用法一致。
; 兼容：chooseHowToInstall 是 2.10.4 起的新拼写，choowHowToInstall 是旧拼写，
;   两者都提供，避免不同 CLI 版本下标题为空。

LangString addOrReinstall 0 "添加/重新安装组件"
LangString alreadyInstalled 0 "已安装"
LangString alreadyInstalledLong 0 "已安装 ${PRODUCTNAME} ${VERSION}。请选择要执行的操作，然后点击「下一步」继续。"
LangString appRunning 0 "${PRODUCTNAME} 正在运行！请先关闭它再重试。"
LangString appRunningOkKill 0 "${PRODUCTNAME} 正在运行！$\n点击「确定」结束它"
LangString chooseMaintenanceOption 0 "请选择要执行的维护操作。"
LangString chooseHowToInstall 0 "请选择安装 ${PRODUCTNAME} 的方式。"
LangString choowHowToInstall 0 "请选择安装 ${PRODUCTNAME} 的方式。"
LangString createDesktop 0 "创建桌面快捷方式"
LangString dontUninstall 0 "不卸载"
LangString dontUninstallDowngrade 0 "不卸载（本安装程序已禁用「降级且不卸载」）"
LangString failedToKillApp 0 "无法结束 ${PRODUCTNAME}，请先手动关闭它再重试"
LangString installingWebview2 0 "正在安装 WebView2…"
LangString newerVersionInstalled 0 "系统中已安装更新版本的 ${PRODUCTNAME}！不建议安装旧版本。如确需安装，建议先卸载当前版本。请选择要执行的操作，然后点击「下一步」继续。"
LangString older 0 "更旧"
LangString olderOrUnknownVersionInstalled 0 "系统中已安装 $R4 版本的 ${PRODUCTNAME}。建议先卸载当前版本再安装。请选择要执行的操作，然后点击「下一步」继续。"
LangString silentDowngrades 0 "本安装程序已禁用降级，无法以静默方式继续，请改用图形界面安装。$\n"
LangString unableToUninstall 0 "无法卸载！"
LangString uninstallApp 0 "卸载 ${PRODUCTNAME}"
LangString uninstallBeforeInstalling 0 "安装前先卸载"
LangString unknown 0 "未知"
LangString webview2AbortError 0 "WebView2 安装失败！没有它本程序无法运行，请重新启动安装程序再试。"
LangString webview2DownloadError 0 "错误：下载 WebView2 失败 - $0"
LangString webview2DownloadSuccess 0 "WebView2 引导程序下载成功"
LangString webview2Downloading 0 "正在下载 WebView2 引导程序…"
LangString webview2InstallError 0 "错误：安装 WebView2 失败，退出码 $1"
LangString webview2InstallSuccess 0 "WebView2 安装成功"
LangString deleteAppData 0 "删除应用数据"

; 本安装器新增的中文消息（仅 hooks / 可选工具页消费，不影响官方模板）
LangString micaRuntimeTitle 0 "云母 · 运行环境"
LangString micaRuntimeText 0 "安装器将创建用户级运行目录，并按需要联网补充运行工具。"
LangString toolsVenvCreating 0 "正在搭建用户级虚拟环境…"
LangString toolsVenvDone 0 "用户级虚拟环境已就绪"
LangString toolsDownloadSkip 0 "未启用工具下载或当前离线，已跳过；不影响主程序安装。"
