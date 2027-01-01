; PickPic Windows installer (NSIS 3, Windows 7 SP1 and later).
; Copyright (C) Yu-Hsiung Chiu
; Licensed under the GNU General Public License version 3 (GPL-3.0-only).
;
; Expected defines (passed by tools/package.sh):
;   VERSION     - Display version, e.g. 0.15.0
;   VI_VERSION  - 4-part numeric version, e.g. 0.15.0.0
;   ARCH        - x64 or x86
;   SRC_DIR     - Folder containing pickpic.exe, README*.md, LICENSE.txt, THIRD-PARTY-LICENSES.txt
;   MODELS_DIR  - Folder containing PP-OCRv6_* and LICENSE.txt
;   ICON_FILE   - Path to pickpic.ico
;   OUT_FILE    - Output installer path

Unicode True
SetCompressor /SOLID lzma
ManifestDPIAware true
ManifestSupportedOS all

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!define APP_NAME "PickPic"
!define APP_EXE "pickpic.exe"
!define APP_URL "https://github.com/yhchiu/PickPic"
!define APP_PUBLISHER "Yu-Hsiung Chiu"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
!define APP_REG_KEY "Software\${APP_NAME}"

Name "${APP_NAME} ${VERSION}"
OutFile "${OUT_FILE}"
RequestExecutionLevel admin
ShowInstDetails show
ShowUnInstDetails show

!if "${ARCH}" == "x64"
  InstallDir "$PROGRAMFILES64\${APP_NAME}"
!else
  InstallDir "$PROGRAMFILES\${APP_NAME}"
!endif
InstallDirRegKey HKLM "${APP_REG_KEY}" "InstallDir"

; --- Interface ---
!define MUI_ABORTWARNING
!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(LaunchPickPic)"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${SRC_DIR}/LICENSE.txt"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "TradChinese"

; --- Version info ---
VIProductVersion "${VI_VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "${APP_NAME} Setup (${ARCH})"
VIAddVersionKey /LANG=${LANG_ENGLISH} "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" "Copyright (C) Yu-Hsiung Chiu. GNU GPL version 3."
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${VERSION}"

; --- Localized strings ---
LangString SecCoreName ${LANG_ENGLISH} "PickPic (required)"
LangString SecCoreName ${LANG_TRADCHINESE} "PickPic 主程式（必選）"
LangString SecCoreDesc ${LANG_ENGLISH} "PickPic screen capture program, documentation, and licenses."
LangString SecCoreDesc ${LANG_TRADCHINESE} "PickPic 螢幕擷取主程式、說明文件與授權資訊。"

LangString SecOcrName ${LANG_ENGLISH} "Text recognition models (OCR)"
LangString SecOcrName ${LANG_TRADCHINESE} "文字辨識模型（OCR）"
LangString SecOcrDesc ${LANG_ENGLISH} "Offline models for reading Chinese, English, Japanese, and Latin text in pictures."
LangString SecOcrDesc ${LANG_TRADCHINESE} "離線辨識圖片中的中文、英文、日文與拉丁字母文字。"

LangString SecDesktopName ${LANG_ENGLISH} "Desktop shortcut"
LangString SecDesktopName ${LANG_TRADCHINESE} "桌面捷徑"
LangString SecDesktopDesc ${LANG_ENGLISH} "Create a shortcut to PickPic on the desktop."
LangString SecDesktopDesc ${LANG_TRADCHINESE} "在桌面建立 PickPic 捷徑。"

LangString LaunchPickPic ${LANG_ENGLISH} "Launch PickPic"
LangString LaunchPickPic ${LANG_TRADCHINESE} "啟動 PickPic"

LangString UninstallShortcut ${LANG_ENGLISH} "Uninstall PickPic"
LangString UninstallShortcut ${LANG_TRADCHINESE} "解除安裝 PickPic"

LangString RequireX64 ${LANG_ENGLISH} "This 64-bit installer requires 64-bit Windows. Please download the x86 installer instead."
LangString RequireX64 ${LANG_TRADCHINESE} "此 64 位元安裝程式需要 64 位元 Windows，請改下載 x86 版本。"

Function .onInit
  !if "${ARCH}" == "x64"
    ${IfNot} ${RunningX64}
      MessageBox MB_OK|MB_ICONSTOP "$(RequireX64)"
      Abort
    ${EndIf}
    SetRegView 64
  !else
    SetRegView 32
  !endif
FunctionEnd

Function un.onInit
  !if "${ARCH}" == "x64"
    SetRegView 64
  !else
    SetRegView 32
  !endif
FunctionEnd

Section "$(SecCoreName)" SecCore
  SectionIn RO
  SetShellVarContext all
  SetOutPath "$INSTDIR"

  ; Ask any running instance to quit before replacing the executable.
  IfFileExists "$INSTDIR\${APP_EXE}" 0 +4
    ExecWait '"$INSTDIR\${APP_EXE}" quit'
    Sleep 600
    ClearErrors

  File "${SRC_DIR}/${APP_EXE}"
  File "${SRC_DIR}/README.md"
  File "${SRC_DIR}/README.zh-TW.md"
  File "${SRC_DIR}/LICENSE.txt"
  File "${SRC_DIR}/THIRD-PARTY-LICENSES.txt"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\$(UninstallShortcut).lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKLM "${APP_REG_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "$(SecOcrName)" SecOcr
  SetOutPath "$INSTDIR\models"
  File "${MODELS_DIR}/PP-OCRv6_small_det.onnx"
  File "${MODELS_DIR}/PP-OCRv6_small_rec.onnx"
  File "${MODELS_DIR}/PP-OCRv6_small_rec.yml"
  File "${MODELS_DIR}/LICENSE.txt"
SectionEnd

Section /o "$(SecDesktopName)" SecDesktop
  SetShellVarContext all
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
SectionEnd

Section -Post
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" "$0"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecCore} "$(SecCoreDesc)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecOcr} "$(SecOcrDesc)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "$(SecDesktopDesc)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetShellVarContext all

  IfFileExists "$INSTDIR\${APP_EXE}" 0 +4
    ExecWait '"$INSTDIR\${APP_EXE}" quit'
    Sleep 600
    ClearErrors

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\README.zh-TW.md"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"

  Delete "$INSTDIR\models\PP-OCRv6_small_det.onnx"
  Delete "$INSTDIR\models\PP-OCRv6_small_rec.onnx"
  Delete "$INSTDIR\models\PP-OCRv6_small_rec.yml"
  Delete "$INSTDIR\models\LICENSE.txt"
  RMDir "$INSTDIR\models"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\$(UninstallShortcut).lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"

  DeleteRegKey HKLM "${UNINSTALL_KEY}"
  DeleteRegKey HKLM "${APP_REG_KEY}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_NAME}"
SectionEnd
