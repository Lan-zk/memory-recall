; Memory Recall Windows Installer (NSIS 3.x, Unicode, MUI2)
;
; Per-user installation under $LOCALAPPDATA\Programs\Memory Recall (no UAC).
; Modifies User PATH safely via built-in nsExec::ExecToStack + PowerShell
; (no third-party EnVar plugin, no 1024-char truncation).
;
; Expected defines (passed by build-windows.ps1):
;   /DVERSION=0.2.9
;   /DVIPRODUCTVERSION=0.2.9.0
;   /DSOURCE_DIR=..\..\dist\windows\Memory Recall
;   /DOUTFILE=..\..\dist\Memory-Recall-0.2.9-windows-x86_64-setup.exe
;   /DICON_PATH=..\assets\AppIcon.ico

Unicode true
SetCompressor /SOLID lzma

!ifndef VERSION
  !define VERSION "0.2.9"
!endif
!ifndef VIPRODUCTVERSION
  !define VIPRODUCTVERSION "0.2.9.0"
!endif
!ifndef SOURCE_DIR
  !define SOURCE_DIR "..\..\dist\windows\Memory Recall"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\..\dist\Memory-Recall-${VERSION}-windows-x86_64-setup.exe"
!endif
!ifndef ICON_PATH
  !define ICON_PATH "..\assets\AppIcon.ico"
!endif

!define APP_NAME "Memory Recall"
!define APP_EXE "memory-recall-app.exe"
!define CLI_EXE "mrecall.exe"
!define REG_APP_KEY "Software\Memory Recall"
!define REG_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MemoryRecall"
!define PUBLISHER "Memory Recall Contributors"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "WinMessages.nsh"
!include "LogicLib.nsh"

Name "${APP_NAME} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${REG_APP_KEY}" "InstallDir"
RequestExecutionLevel user
BrandingText "${APP_NAME} ${VERSION}"

VIProductVersion "${VIPRODUCTVERSION}"
VIAddVersionKey /LANG=1033 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1033 "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey /LANG=1033 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Apache License 2.0"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"

; Installer icons & MUI2 configuration
!define MUI_ICON "${ICON_PATH}"
!define MUI_UNICON "${ICON_PATH}"
!define MUI_ABORTWARNING
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${REG_APP_KEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"

; Finish page launch option
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(LAUNCH_APP)"

; Installer pages
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; Uninstaller pages
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; Languages (Simplified Chinese + English)
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

; Localized strings
LangString SEC_CORE_NAME ${LANG_SIMPCHINESE} "Memory Recall 核心程序（必需）"
LangString SEC_CORE_NAME ${LANG_ENGLISH} "Memory Recall Core (Required)"
LangString SEC_CORE_DESC ${LANG_SIMPCHINESE} "安装桌面应用、mrecall CLI（含 MCP Server）及内置 Agent Skill。"
LangString SEC_CORE_DESC ${LANG_ENGLISH} "Install the desktop app, mrecall CLI (with MCP server), and bundled Agent Skill."

LangString SEC_DESKTOP_NAME ${LANG_SIMPCHINESE} "创建桌面快捷方式"
LangString SEC_DESKTOP_NAME ${LANG_ENGLISH} "Create Desktop shortcut"
LangString SEC_DESKTOP_DESC ${LANG_SIMPCHINESE} "在桌面创建 Memory Recall 启动图标。"
LangString SEC_DESKTOP_DESC ${LANG_ENGLISH} "Create a Memory Recall shortcut on your Desktop."

LangString SEC_PATH_NAME ${LANG_SIMPCHINESE} "将 mrecall 添加到用户 PATH"
LangString SEC_PATH_NAME ${LANG_ENGLISH} "Add mrecall to User PATH"
LangString SEC_PATH_DESC ${LANG_SIMPCHINESE} "安全追加安装目录到当前用户的 PATH 环境变量（不截断长 PATH，无需管理员权限）。"
LangString SEC_PATH_DESC ${LANG_ENGLISH} "Safely append the install directory to your User PATH (no 1024-char truncation, no admin required)."

LangString UNINSTALL_SHORTCUT ${LANG_SIMPCHINESE} "卸载 Memory Recall"
LangString UNINSTALL_SHORTCUT ${LANG_ENGLISH} "Uninstall Memory Recall"

LangString LAUNCH_APP ${LANG_SIMPCHINESE} "立即启动 Memory Recall"
LangString LAUNCH_APP ${LANG_ENGLISH} "Launch Memory Recall now"

LangString PATH_ADD_FAILED ${LANG_SIMPCHINESE} "警告：未能自动更新用户 PATH（退出码 $0）。您可以手动添加：$INSTDIR"
LangString PATH_ADD_FAILED ${LANG_ENGLISH} "Warning: Could not update User PATH automatically (exit code $0). You can add it manually: $INSTDIR"

Function .onInit
  SetShellVarContext current
  IfSilent skip_lang
    !insertmacro MUI_LANGDLL_DISPLAY
  skip_lang:
  ; Silent in-app update (/S /MRPID=<pid>): wait for the previous app process to
  ; exit before overwriting binaries (mirrors the macOS/Linux apply-update.sh wait).
  ${If} ${Silent}
    ${GetParameters} $0
    ${GetOptions} $0 "/MRPID=" $1
    ${If} $1 != ""
      System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i $1) p .r2'
      ${If} $2 != 0
        System::Call 'kernel32::WaitForSingleObject(p $2, i 20000)'
        System::Call 'kernel32::CloseHandle(p $2)'
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

; Silent in-app update relaunches the app itself; the finish page launch checkbox
; (MUI_FINISHPAGE_RUN) never runs when /S is passed.
Function .onInstSuccess
  ${If} ${Silent}
    Exec '"$INSTDIR\${APP_EXE}"'
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext current
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

; Safe User PATH add/remove helpers using built-in nsExec + PowerShell.
; Passes $INSTDIR and $PROFILE\.memory-recall\bin via environment variables to safely
; handle spaces, apostrophes, and Unicode paths without shell-quoting bugs.
; Ensures %USERPROFILE%\.memory-recall\bin precedes $INSTDIR so Skill, MCP, and Hook
; always share a single mrecall.exe entry point.
Function AddToUserPath
  Push $0
  Push $1
  System::Call 'kernel32::SetEnvironmentVariable(t "MRECALL_INSTDIR", t "$INSTDIR")'
  System::Call 'kernel32::SetEnvironmentVariable(t "MRECALL_STABLE_BIN", t "$PROFILE\.memory-recall\bin")'
  nsExec::ExecToStack `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$inst = [Environment]::GetEnvironmentVariable('MRECALL_INSTDIR','Process').Trim().TrimEnd('\'); $$stable = [Environment]::GetEnvironmentVariable('MRECALL_STABLE_BIN','Process').Trim().TrimEnd('\'); $$raw = [Environment]::GetEnvironmentVariable('Path','User'); if ($$null -eq $$raw) { $$raw = '' }; $$parts = @(); foreach ($$entry in ($$raw -split ';')) { $$t = $$entry.Trim(); if ($$t -ne '' -and -not $$t.TrimEnd('\').Equals($$stable, [StringComparison]::OrdinalIgnoreCase)) { $$parts += $$t } }; $$instIdx = -1; for ($$i = 0; $$i -lt $$parts.Count; $$i++) { if ($$parts[$$i].TrimEnd('\').Equals($$inst, [StringComparison]::OrdinalIgnoreCase)) { $$instIdx = $$i; break } }; $$out = @(); if ($$instIdx -ge 0) { for ($$i = 0; $$i -lt $$parts.Count; $$i++) { if ($$i -eq $$instIdx) { $$out += $$stable }; $$out += $$parts[$$i] } } else { $$out = @() + $$parts + $$stable + $$inst }; [Environment]::SetEnvironmentVariable('Path', ($$out -join ';'), 'User')"`
  Pop $0
  Pop $1
  ${If} $0 != 0
    DetailPrint "$(PATH_ADD_FAILED)"
  ${Else}
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

Function un.RemoveFromUserPath
  Push $0
  Push $1
  System::Call 'kernel32::SetEnvironmentVariable(t "MRECALL_INSTDIR", t "$INSTDIR")'
  System::Call 'kernel32::SetEnvironmentVariable(t "MRECALL_STABLE_BIN", t "$PROFILE\.memory-recall\bin")'
  nsExec::ExecToStack `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$inst = [Environment]::GetEnvironmentVariable('MRECALL_INSTDIR','Process').Trim().TrimEnd('\'); $$stable = [Environment]::GetEnvironmentVariable('MRECALL_STABLE_BIN','Process').Trim().TrimEnd('\'); $$raw = [Environment]::GetEnvironmentVariable('Path','User'); if ($$null -eq $$raw) { exit 0 }; $$parts = @($$raw -split ';' | Where-Object { $$t = $$_.Trim(); $$t -ne '' -and -not $$t.TrimEnd('\').Equals($$inst, [StringComparison]::OrdinalIgnoreCase) -and -not $$t.TrimEnd('\').Equals($$stable, [StringComparison]::OrdinalIgnoreCase) }); [Environment]::SetEnvironmentVariable('Path', ($$parts -join ';'), 'User')"`
  Pop $0
  Pop $1
  ${If} $0 == 0
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

Section "$(SEC_CORE_NAME)" SecCore
  SectionIn RO
  SetShellVarContext current
  SetOutPath "$INSTDIR"

  File "${SOURCE_DIR}\${APP_EXE}"
  File "${SOURCE_DIR}\${CLI_EXE}"
  File "${SOURCE_DIR}\AppIcon.ico"

  ; Seed unified stable CLI entry so Skill, MCP, and Hook share %USERPROFILE%\.memory-recall\bin\mrecall.exe
  CreateDirectory "$PROFILE\.memory-recall\bin"
  CopyFiles /SILENT "$INSTDIR\${CLI_EXE}" "$PROFILE\.memory-recall\bin\${CLI_EXE}"

  SetOutPath "$INSTDIR\skills\memory-recall"
  File "${SOURCE_DIR}\skills\memory-recall\SKILL.md"

  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Start Menu shortcuts
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\AppIcon.ico" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\$(UNINSTALL_SHORTCUT).lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\AppIcon.ico" 0

  ; Persist install directory and Add/Remove Programs metadata (per-user HKCU)
  WriteRegStr HKCU "${REG_APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${REG_UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${REG_UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REG_UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${REG_UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\AppIcon.ico"
  WriteRegStr HKCU "${REG_UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${REG_UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${REG_UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${REG_UNINSTALL_KEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${REG_UNINSTALL_KEY}" "EstimatedSize" "$0"
SectionEnd

Section "$(SEC_DESKTOP_NAME)" SecDesktop
  SetShellVarContext current
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\AppIcon.ico" 0
SectionEnd

Section "$(SEC_PATH_NAME)" SecPath
  Call AddToUserPath
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecCore} "$(SEC_CORE_DESC)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "$(SEC_DESKTOP_DESC)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} "$(SEC_PATH_DESC)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetShellVarContext current

  ; Clean all Agent MCP/Skill/Hooks before deleting binaries (keeps ~/.memory-recall intact).
  ; NSIS handles RemoveFromUserPath and deleting $INSTDIR below.
  ${If} ${FileExists} "$INSTDIR\${CLI_EXE}"
    nsExec::ExecToStack '"$INSTDIR\${CLI_EXE}" uninstall --yes --keep-cli --json'
    Pop $0
    Pop $1
  ${EndIf}

  Call un.RemoveFromUserPath

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\$(UNINSTALL_SHORTCUT).lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  Delete "$INSTDIR\skills\memory-recall\SKILL.md"
  RMDir "$INSTDIR\skills\memory-recall"
  RMDir "$INSTDIR\skills"

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\${CLI_EXE}"
  Delete "$INSTDIR\AppIcon.ico"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${REG_UNINSTALL_KEY}"
  DeleteRegKey HKCU "${REG_APP_KEY}"
SectionEnd
