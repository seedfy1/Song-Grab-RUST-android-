; 肥鱼音乐 · 云母 Mica 汉化 NSIS 安装器【语法/汉化可编译验证稿】
; 用途：用 makensis 编译本文件，验证 MUI2 中文、云母位图/配色、Mica DWM 宏、
;       SimpChinese.nsh 与 installer-hooks.nsh 的 NSIS 语法。
; 正式交付仍走 tauri.conf.json + installerHooks（本文件不替换 Tauri 官方模板）。
; 编码 UTF-8 无 BOM。

!define PRODUCTNAME "肥鱼音乐"
!define VERSION "1.0.5"
!define MICA_HEADER "nsis\mica-header.bmp"
!define MICA_SIDEBAR "nsis\mica-sidebar.bmp"

Name "${PRODUCTNAME} ${VERSION}"
OutFile "肥鱼音乐_云母安装器预览.exe"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCTNAME}"
RequestExecutionLevel user
Unicode true

!include "MUI2.nsh"
!include "LogicLib.nsh"

; ---- 材质对齐：mica 档浅色 token（main.js MICA_CSS:1796-1802）----
; --mica-base #EEF3F9 / --mica-base-alt #DCE8F5 / 文本 #1B2029
!define MUI_BGCOLOR "EEF3F9"
!define MUI_TEXTCOLOR "1B2029"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "${MICA_HEADER}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${MICA_SIDEBAR}"
!define MUI_ABORTWARNING
!define MUI_CUSTOMFUNCTION_GUIINIT ApplyMicaBackdropForPreview

; ---- 汉化页面文案 ----
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 ${PRODUCTNAME} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "安装向导将把 ${PRODUCTNAME} 安装到你的用户目录，无需管理员权限。$\r$\n$\r$\n安装界面采用与「云母 Mica」档一致的配色；在 Windows 11 上会启用系统云母背景材质。$\r$\n$\r$\n点击「下一步」继续。"
!define MUI_DIRECTORYPAGE_TEXT_TOP "选择 ${PRODUCTNAME} 的安装位置（默认仅当前用户）"
!define MUI_FINISHPAGE_LINK "查看开源许可与对应源码"
; MUI2 官方允许 LINK_LOCATION 为网站或本地文件/目录（含空格也不用加引号）。
; 指向 PrepareUserRuntime 已建好的 licenses 目录，中文文案与点击结果一致；
; 许可全文由正式交付的 bundle.resources 或 POSTINSTALL 落地。
!define MUI_FINISHPAGE_LINK_LOCATION "$INSTDIR\licenses"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; 中文语言：NSIS 官方 SimpChinese 语言文件 + 本包自定义消息
!insertmacro MUI_LANGUAGE "SimpChinese"
!include "nsis\SimpChinese.nsh"
!include "nsis\installer-hooks.nsh"

; GUIInit 时应用系统 Mica（MUI2 官方自定义函数钩子）
Function ApplyMicaBackdropForPreview
  Call ApplyMicaBackdrop
FunctionEnd

Section "肥鱼音乐 主程序" SEC_MAIN
  SectionIn RO
  Call PrepareUserRuntime
  SetOutPath "$INSTDIR"
  DetailPrint "$(installingWebview2)"
SectionEnd

Section /o "工具与虚拟环境（可选，需联网）" SEC_TOOLS
  Call OptionalToolsAndVenv
SectionEnd

LangString DESC_SEC_MAIN ${LANG_SIMPCHINESE} "安装主程序与用户级运行环境目录。"
LangString DESC_SEC_TOOLS ${LANG_SIMPCHINESE} "按环境变量显式开启后联网下载白名单工具，并用系统 Python 搭建用户级虚拟环境；失败不影响主程序。"
!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_MAIN} $(DESC_SEC_MAIN)
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_TOOLS} $(DESC_SEC_TOOLS)
!insertmacro MUI_FUNCTION_DESCRIPTION_END
