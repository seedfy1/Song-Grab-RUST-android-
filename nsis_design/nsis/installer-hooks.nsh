; 肥鱼音乐 · Tauri NSIS 安装器钩子
; 通过 tauri.conf.json > bundle.windows.nsis.installerHooks 注入，不替换官方模板。
; 编码 UTF-8 无 BOM。依赖 ${If}/${EndIf}（LogicLib，官方模板已包含）。
;
; 三件事：
;  1) 云母 Mica：Win11 22621+ 对安装器窗口应用 DWMSBT_MAINWINDOW，旧系统回落；
;  2) 用户级运行环境：建 %LOCALAPPDATA%\SongGrab\runtime 骨架 + 许可文本落地；
;  3) 可选「联网下载工具 + 搭建虚拟环境」：由环境变量显式开启、仅 https、失败不阻断。

!ifndef SONGGRAB_NSIS_HOOKS
!define SONGGRAB_NSIS_HOOKS

; ---------------------------------------------------------------- 1. 云母 Mica
Function ApplyMicaBackdrop
  ; DWMWA_SYSTEMBACKDROP_TYPE = 38, DWMSBT_MAINWINDOW = 2（Win11 22621+）
  ; ${If} ... >= ... 由 LogicLib 映射为 IntCmp（数字比较），读不到注册表时 $0 为空按 0 处理，
  ; 自然走回落，不会把未知版本误判为新系统。
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuild"
  ${If} $0 >= 22621
    System::Call 'dwmapi::DwmSetWindowAttribute(i $HWNDPARENT, i 38, *i 2, i 4) i .r1'
    ${If} $1 == 0
      Return
    ${EndIf}
  ${EndIf}
  ; 旧版/失败回落：DWMWA_MICA_EFFECT = 1029，BOOL 值 1（仍可能被 DWM 忽略，静默即可）
  System::Call 'dwmapi::DwmSetWindowAttribute(i $HWNDPARENT, i 1029, *i 1, i 4) i .r1'
FunctionEnd

; ---------------------------------------------------------------- 2. 用户级运行环境
Function PrepareUserRuntime
  ; currentUser 安装已落在 %LOCALAPPDATA%，这里只建隔离运行目录骨架
  CreateDirectory "$LOCALAPPDATA\SongGrab\runtime"
  CreateDirectory "$LOCALAPPDATA\SongGrab\runtime\venv"
  ; AGPL-3.0 上游衍生二进制随单文件 exe 分发时的对应源码/许可告知落地：
  ; 具体文件由 bundle.resources 或 POSTINSTALL 复制（见设计文档第 5 节），此处保证目录存在。
  CreateDirectory "$INSTDIR\licenses"
FunctionEnd

; ---------------------------------------------------------------- 3. 可选工具下载 + 虚拟环境
Function OptionalToolsAndVenv
  ; 显式开启：SONGGRAB_INSTALL_TOOLS=1；工具地址由 SONGGRAB_TOOL_URL 提供，仅接受 https
  ReadEnvStr $0 "SONGGRAB_INSTALL_TOOLS"
  ${If} $0 != "1"
    DetailPrint "$(toolsDownloadSkip)"
    Return
  ${EndIf}
  ; SONGGRAB_TOOL_URL 来自本机环境变量（非网络输入），nsExec 直接 CreateProcess、
  ; 不经 cmd.exe，URL 与输出路径均已用双引号包裹；仍要求调用方给出不含引号/空格/换行的干净 URL。
  ReadEnvStr $1 "SONGGRAB_TOOL_URL"
  StrCpy $2 "$1" 8
  ${If} $2 != "https://"
    DetailPrint "$(toolsDownloadSkip)"
    Return
  ${EndIf}
  ; 用 NSIS 自带的 nsExec.dll 调系统 curl.exe（仅 https），不依赖第三方 inetc.dll。
  ; --proto-redir "=https" 单独限制重定向：curl 默认重定向允许 HTTP/HTTPS/FTP/FTPS，
  ; --proto 管不到跟随 -L 后的协议；--max-redirs 限跳转层数。
  ; /TIMEOUT=70000 是 nsExec 等待输出的兜底（curl -s 无输出，配合 --max-time 60）。
  ; 缺 curl、下载失败或超时只中文提示并跳过，不中止安装。
  nsExec::ExecToStack /TIMEOUT=70000 'curl.exe --proto "=https" --proto-redir "=https" --tlsv1.2 --max-redirs 5 --connect-timeout 15 -fsSL --max-time 60 "$1" -o "$LOCALAPPDATA\SongGrab\runtime\tool.bin"'
  ; nsExec::ExecToStack 依次压入「返回码」与「输出文本」，两次 Pop 保持栈平衡。
  Pop $3
  Pop $0
  ${If} $3 != "0"
    DetailPrint "$(toolsDownloadSkip)"
    Return
  ${EndIf}
  DetailPrint "$(toolsVenvCreating)"
  ; 用系统 Python 搭用户级虚拟环境；无 Python 时以退出码静默跳过
  nsExec::ExecToStack /TIMEOUT=120000 'python -m venv "$LOCALAPPDATA\SongGrab\runtime\venv"'
  Pop $4
  Pop $0
  ${If} $4 == "0"
    DetailPrint "$(toolsVenvDone)"
  ${Else}
    DetailPrint "$(toolsDownloadSkip)"
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- 钩子入口
!macro NSIS_HOOK_PREINSTALL
  Call ApplyMicaBackdrop
  Call PrepareUserRuntime
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Call OptionalToolsAndVenv
!macroend

; PREUNINSTALL / POSTUNINSTALL 不动：不清理用户数据，由官方卸载器按 deleteAppData 选项处理。

!endif
