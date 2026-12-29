; Per-user MUI2 installer. From the repo root:
;   makensis /INPUTCHARSET UTF8 /DVERSION=0.4.1 installer\ankar.nsi
; Writes ..\dist\Ankar-Setup-${VERSION}.exe.
; Never reads or deletes %APPDATA%\Ankar (settings and sessions stay).

Unicode true

!ifndef VERSION
  !define VERSION "0.4.1"
!endif

!include "MUI2.nsh"
!include "FileFunc.nsh"
!insertmacro GetParameters
!insertmacro GetOptions

Name "Ankar"
OutFile "..\dist\Ankar-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Ankar"
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "InstallLocation"
RequestExecutionLevel user
ShowInstDetails hide
ShowUninstDetails hide

!define MUI_ABORTWARNING
!define MUI_ICON "..\assets\ankar.ico"
!define MUI_UNICON "..\assets\ankar.ico"

!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "Software\Ankar"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

!define MUI_FINISHPAGE_RUN "$INSTDIR\ankar.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(ANKAR_FINISH_RUN)"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(ANKAR_UNCONFIRM)"

; Pages, then uninstall pages, then languages. MUI warns if that order changes.
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"

!insertmacro MUI_RESERVEFILE_LANGDLL

LangString ANKAR_SEC_CORE ${LANG_ENGLISH} "Core"
LangString ANKAR_SEC_CORE ${LANG_SPANISH} "Núcleo"
LangString ANKAR_SEC_PATH ${LANG_ENGLISH} "Add to user PATH"
LangString ANKAR_SEC_PATH ${LANG_SPANISH} "Agregar al PATH del usuario"
LangString ANKAR_SEC_DESKTOP ${LANG_ENGLISH} "Desktop shortcut"
LangString ANKAR_SEC_DESKTOP ${LANG_SPANISH} "Acceso directo en el escritorio"
LangString ANKAR_SEC_EXPLORER ${LANG_ENGLISH} "Explorer context menu"
LangString ANKAR_SEC_EXPLORER ${LANG_SPANISH} "Menú contextual del Explorador"

LangString ANKAR_DESC_CORE ${LANG_ENGLISH} "Required. Installs Ankar, ConPTY, and the Start menu shortcut."
LangString ANKAR_DESC_CORE ${LANG_SPANISH} "Obligatorio. Instala Ankar, ConPTY y el acceso del menú Inicio."
LangString ANKAR_DESC_PATH ${LANG_ENGLISH} "Add the install folder to your user PATH. Existing entries are kept."
LangString ANKAR_DESC_PATH ${LANG_SPANISH} "Agrega la carpeta de instalación al PATH del usuario. Las entradas existentes se conservan."
LangString ANKAR_DESC_DESKTOP ${LANG_ENGLISH} "Create a shortcut on the desktop."
LangString ANKAR_DESC_DESKTOP ${LANG_SPANISH} "Crea un acceso directo en el escritorio."
LangString ANKAR_DESC_EXPLORER ${LANG_ENGLISH} "Add Open in Ankar when you right-click a folder."
LangString ANKAR_DESC_EXPLORER ${LANG_SPANISH} "Agrega Abrir en Ankar al hacer clic derecho en una carpeta."

LangString ANKAR_CTX ${LANG_ENGLISH} "Open in Ankar"
LangString ANKAR_CTX ${LANG_SPANISH} "Abrir en Ankar"
LangString ANKAR_FINISH_RUN ${LANG_ENGLISH} "Launch Ankar"
LangString ANKAR_FINISH_RUN ${LANG_SPANISH} "Iniciar Ankar"
LangString ANKAR_UNCONFIRM ${LANG_ENGLISH} "Ankar will be removed for this user. Settings and sessions in %APPDATA%\Ankar are kept."
LangString ANKAR_UNCONFIRM ${LANG_SPANISH} "Ankar se quitará de este usuario. La configuración y las sesiones en %APPDATA%\Ankar se conservan."
LangString ANKAR_PATH_FAIL ${LANG_ENGLISH} "Could not add Ankar to PATH. Your PATH was not changed."
LangString ANKAR_PATH_FAIL ${LANG_SPANISH} "No se pudo agregar Ankar al PATH. El PATH no se modificó."

Var AnkarPathOn
Var AnkarDesktopOn
Var AnkarExplorerOn

Section "$(ANKAR_SEC_CORE)" SecCore
  SectionIn RO
  Call CloseRunningAnkar

  SetOutPath "$INSTDIR"
  File "..\target\release\ankar.exe"
  File "..\target\release\conpty.dll"
  File "..\assets\ankar.ico"

  SetOutPath "$INSTDIR\x64"
  File "..\target\release\x64\OpenConsole.exe"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "DisplayName" "Ankar"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "Publisher" "MtGhozt"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "DisplayIcon" "$INSTDIR\ankar.exe"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "NoRepair" 1

  CreateShortCut "$SMPROGRAMS\Ankar.lnk" "$INSTDIR\ankar.exe" "" "$INSTDIR\ankar.exe" 0

  ; Same AUMID that src/notify.rs registers: Windows shows "Ankar" and this icon on toasts.
  WriteRegStr HKCU "Software\Classes\AppUserModelId\MtGhozt.Ankar" "DisplayName" "Ankar"
  WriteRegStr HKCU "Software\Classes\AppUserModelId\MtGhozt.Ankar" "IconUri" "$INSTDIR\ankar.ico"
SectionEnd

Section "$(ANKAR_SEC_PATH)" SecPath
  StrCpy $AnkarPathOn "1"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "PathComponent" 1
  ClearErrors
  ExecWait '"$INSTDIR\ankar.exe" --path-add "$INSTDIR"' $0
  IfErrors secpath_fail
  IntCmp $0 0 secpath_ok
secpath_fail:
  IfSilent secpath_ok
  MessageBox MB_OK|MB_ICONEXCLAMATION "$(ANKAR_PATH_FAIL)" /SD IDOK
secpath_ok:
SectionEnd

Section "$(ANKAR_SEC_DESKTOP)" SecDesktop
  StrCpy $AnkarDesktopOn "1"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "DesktopComponent" 1
  CreateShortCut "$DESKTOP\Ankar.lnk" "$INSTDIR\ankar.exe" "" "$INSTDIR\ankar.exe" 0
SectionEnd

Section "$(ANKAR_SEC_EXPLORER)" SecExplorer
  StrCpy $AnkarExplorerOn "1"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "ExplorerComponent" 1
  Call WriteExplorerMenu
SectionEnd

Section "-AnkarOptionalOff"
  StrCmp $AnkarPathOn "1" opt_path_done
  IfSilent opt_path_done
    ExecWait '"$INSTDIR\ankar.exe" --path-remove "$INSTDIR"' $0
    WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "PathComponent" 0
opt_path_done:
  StrCmp $AnkarDesktopOn "1" opt_desktop_done
  IfSilent opt_desktop_done
    Delete "$DESKTOP\Ankar.lnk"
    WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "DesktopComponent" 0
opt_desktop_done:
  StrCmp $AnkarExplorerOn "1" opt_explorer_done
  IfSilent opt_explorer_done
    Call RemoveExplorerMenu
    WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "ExplorerComponent" 0
opt_explorer_done:
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecCore} $(ANKAR_DESC_CORE)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} $(ANKAR_DESC_PATH)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(ANKAR_DESC_DESKTOP)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecExplorer} $(ANKAR_DESC_EXPLORER)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  ; Do not read, write, or delete $APPDATA\Ankar.

  Call un.CloseRunningAnkar

  Delete "$SMPROGRAMS\Ankar.lnk"
  Delete "$DESKTOP\Ankar.lnk"
  Call un.RemoveExplorerMenu
  ExecWait '"$INSTDIR\ankar.exe" --path-remove "$INSTDIR"' $0

  Delete "$INSTDIR\x64\OpenConsole.exe"
  RMDir "$INSTDIR\x64"
  Delete "$INSTDIR\ankar.exe"
  Delete "$INSTDIR\ankar.ico"
  Delete "$INSTDIR\conpty.dll"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\MtGhozt.Ankar"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Ankar"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar"
  DeleteRegValue HKCU "Software\Ankar" "Installer Language"
  DeleteRegKey /ifempty HKCU "Software\Ankar"
SectionEnd

Function .onInit
  SetShellVarContext current
  !insertmacro MUI_LANGDLL_DISPLAY
  ; Silent update: keep previously selected optional components only.
  ; A prior install with no flag checks existing shortcuts/keys. Fresh silent install keeps defaults.
  IfSilent oninit_silent oninit_done
oninit_silent:
  ClearErrors
  ReadRegDWORD $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "PathComponent"
  IfErrors oninit_path_legacy
  IntCmp $0 1 oninit_check_desktop
  Goto oninit_path_off
oninit_path_legacy:
  ClearErrors
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "InstallLocation"
  IfErrors oninit_done
oninit_path_off:
  !insertmacro UnselectSection ${SecPath}
oninit_check_desktop:
  ClearErrors
  ReadRegDWORD $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "DesktopComponent"
  IfErrors oninit_desktop_legacy
  IntCmp $0 1 oninit_check_explorer
  Goto oninit_desktop_off
oninit_desktop_legacy:
  IfFileExists "$DESKTOP\Ankar.lnk" oninit_check_explorer oninit_desktop_off
oninit_desktop_off:
  !insertmacro UnselectSection ${SecDesktop}
oninit_check_explorer:
  ClearErrors
  ReadRegDWORD $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "ExplorerComponent"
  IfErrors oninit_explorer_legacy
  IntCmp $0 1 oninit_done
  Goto oninit_explorer_off
oninit_explorer_legacy:
  ClearErrors
  ReadRegStr $2 HKCU "Software\Classes\Directory\shell\Ankar\command" ""
  IfErrors oninit_explorer_off oninit_done
oninit_explorer_off:
  !insertmacro UnselectSection ${SecExplorer}
oninit_done:
FunctionEnd

Function un.onInit
  SetShellVarContext current
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

; /RELAUNCH: Ankar exits itself so sessions save. Otherwise force-close, then wait
; until ankar.exe is not locked (up to ~10 s) before the copy.
Function CloseRunningAnkar
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RELAUNCH" $R1
  IfErrors close_kill close_wait
close_kill:
  nsExec::ExecToStack 'taskkill /F /IM ankar.exe'
  Pop $0
  Pop $1
close_wait:
  IfFileExists "$INSTDIR\ankar.exe" 0 close_done
  StrCpy $R8 0
close_try:
  ClearErrors
  FileOpen $R9 "$INSTDIR\ankar.exe" a
  IfErrors close_sleep
  FileClose $R9
  Goto close_done
close_sleep:
  IntCmp $R8 50 close_done
  Sleep 200
  IntOp $R8 $R8 + 1
  Goto close_try
close_done:
FunctionEnd

Function un.CloseRunningAnkar
  nsExec::ExecToStack 'taskkill /F /IM ankar.exe'
  Pop $0
  Pop $1
  IfFileExists "$INSTDIR\ankar.exe" 0 un_close_done
  StrCpy $R8 0
un_close_try:
  ClearErrors
  FileOpen $R9 "$INSTDIR\ankar.exe" a
  IfErrors un_close_sleep
  FileClose $R9
  Goto un_close_done
un_close_sleep:
  IntCmp $R8 50 un_close_done
  Sleep 200
  IntOp $R8 $R8 + 1
  Goto un_close_try
un_close_done:
FunctionEnd

Function .onInstSuccess
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RELAUNCH" $R1
  IfErrors relaunch_done
  Exec '"$INSTDIR\ankar.exe"'
relaunch_done:
FunctionEnd

Function WriteExplorerMenu
  ; ankar.exe sanitizes Explorer's drive-root `C:\"` trailing-backslash quote artifact.
  WriteRegStr HKCU "Software\Classes\Directory\shell\Ankar" "" "$(ANKAR_CTX)"
  WriteRegStr HKCU "Software\Classes\Directory\shell\Ankar" "Icon" "$INSTDIR\ankar.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\shell\Ankar\command" "" '"$INSTDIR\ankar.exe" "%V"'
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\Ankar" "" "$(ANKAR_CTX)"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\Ankar" "Icon" "$INSTDIR\ankar.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\Ankar\command" "" '"$INSTDIR\ankar.exe" "%V"'
  WriteRegStr HKCU "Software\Classes\Drive\shell\Ankar" "" "$(ANKAR_CTX)"
  WriteRegStr HKCU "Software\Classes\Drive\shell\Ankar" "Icon" "$INSTDIR\ankar.exe,0"
  WriteRegStr HKCU "Software\Classes\Drive\shell\Ankar\command" "" '"$INSTDIR\ankar.exe" "%V"'
FunctionEnd

!macro ANKAR_REMOVE_EXPLORER UN
Function ${UN}RemoveExplorerMenu
  DeleteRegKey HKCU "Software\Classes\Directory\shell\Ankar"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\Ankar"
  DeleteRegKey HKCU "Software\Classes\Drive\shell\Ankar"
FunctionEnd
!macroend
!insertmacro ANKAR_REMOVE_EXPLORER ""
!insertmacro ANKAR_REMOVE_EXPLORER "un."
