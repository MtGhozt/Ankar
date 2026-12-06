; Per-user MUI2 installer. From the repo root:
;   makensis /INPUTCHARSET UTF8 /DVERSION=0.1.1 installer\ankar.nsi
; Writes ..\dist\Ankar-Setup-${VERSION}.exe.
; Never reads or deletes %APPDATA%\Ankar (settings and sessions stay).

Unicode true

!ifndef VERSION
  !define VERSION "0.1.1"
!endif

!include "MUI2.nsh"
!include "WinMessages.nsh"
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

Var AnkarPathOn
Var AnkarDesktopOn
Var AnkarExplorerOn

Section "$(ANKAR_SEC_CORE)" SecCore
  SectionIn RO
  Call CloseRunningAnkar

  SetOutPath "$INSTDIR"
  File "..\target\release\ankar.exe"
  File "..\target\release\conpty.dll"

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
SectionEnd

Section "$(ANKAR_SEC_PATH)" SecPath
  StrCpy $AnkarPathOn "1"
  Call AddInstDirToPath
SectionEnd

Section "$(ANKAR_SEC_DESKTOP)" SecDesktop
  StrCpy $AnkarDesktopOn "1"
  CreateShortCut "$DESKTOP\Ankar.lnk" "$INSTDIR\ankar.exe" "" "$INSTDIR\ankar.exe" 0
SectionEnd

Section "$(ANKAR_SEC_EXPLORER)" SecExplorer
  StrCpy $AnkarExplorerOn "1"
  Call WriteExplorerMenu
SectionEnd

Section "-AnkarOptionalOff"
  StrCmp $AnkarPathOn "1" +2
    Call RemoveInstDirFromPath
  StrCmp $AnkarDesktopOn "1" +2
    Delete "$DESKTOP\Ankar.lnk"
  StrCmp $AnkarExplorerOn "1" +2
    Call RemoveExplorerMenu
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
  Call un.RemoveInstDirFromPath

  Delete "$INSTDIR\x64\OpenConsole.exe"
  RMDir "$INSTDIR\x64"
  Delete "$INSTDIR\ankar.exe"
  Delete "$INSTDIR\conpty.dll"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar"
  DeleteRegValue HKCU "Software\Ankar" "Installer Language"
  DeleteRegKey /ifempty HKCU "Software\Ankar"
SectionEnd

Function .onInit
  SetShellVarContext current
  !insertmacro MUI_LANGDLL_DISPLAY
  Call CloseRunningAnkar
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
  WriteRegStr HKCU "Software\Classes\Directory\shell\Ankar" "" "$(ANKAR_CTX)"
  WriteRegStr HKCU "Software\Classes\Directory\shell\Ankar" "Icon" "$INSTDIR\ankar.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\shell\Ankar\command" "" '"$INSTDIR\ankar.exe" "%V"'
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\Ankar" "" "$(ANKAR_CTX)"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\Ankar" "Icon" "$INSTDIR\ankar.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\Ankar\command" "" '"$INSTDIR\ankar.exe" "%V"'
FunctionEnd

!macro ANKAR_REMOVE_EXPLORER UN
Function ${UN}RemoveExplorerMenu
  DeleteRegKey HKCU "Software\Classes\Directory\shell\Ankar"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\Ankar"
FunctionEnd
!macroend
!insertmacro ANKAR_REMOVE_EXPLORER ""
!insertmacro ANKAR_REMOVE_EXPLORER "un."

Function AddInstDirToPath
  StrCpy $3 "$INSTDIR"
  StrCpy $5 $3 1 -1
  StrCmp $5 "\" 0 add_read
  StrCpy $3 $3 -1

add_read:
  ClearErrors
  ReadRegStr $0 HKCU "Environment" "Path"
  IfErrors add_write_new
  StrCpy $1 "$0"
  StrCmp $0 "" add_write_new

  StrCpy $5 $0 1 -1
  StrCmp $5 ";" add_scan_ready
  StrCpy $0 "$0;"

add_scan_ready:
add_loop:
  StrCmp $0 "" add_append
  StrCpy $2 ""
  StrCpy $6 0
add_scan:
  StrCpy $5 $0 1 $6
  StrCmp $5 "" add_append
  StrCmp $5 ";" add_cut
  StrCpy $2 "$2$5"
  IntOp $6 $6 + 1
  Goto add_scan
add_cut:
  IntOp $6 $6 + 1
  StrCpy $0 $0 "" $6
  StrCmp $2 "" add_loop
  StrCpy $7 "$2"
  StrCpy $5 $7 1 -1
  StrCmp $5 "\" 0 add_cmp
  StrCpy $7 $7 -1
add_cmp:
  System::Call 'kernel32::lstrcmpiW(w r7, w r3) i.r5'
  StrCmp $5 0 add_end add_loop

add_append:
  StrCpy $5 $1 1 -1
  StrCmp $5 ";" 0 add_join
  StrCpy $1 $1 -1
add_join:
  StrCmp $1 "" add_write_new
  ClearErrors
  WriteRegExpandStr HKCU "Environment" "Path" "$1;$3"
  Goto add_broadcast

add_write_new:
  ClearErrors
  WriteRegExpandStr HKCU "Environment" "Path" "$3"

add_broadcast:
  System::Call 'user32::SendMessageTimeoutW(i 0xffff, i ${WM_SETTINGCHANGE}, i 0, w "Environment", i 2, i 5000, *i.r5)'

add_end:
FunctionEnd

!macro ANKAR_REMOVE_PATH UN
Function ${UN}RemoveInstDirFromPath
  StrCpy $3 "$INSTDIR"
  StrCpy $5 $3 1 -1
  StrCmp $5 "\" 0 rm_read
  StrCpy $3 $3 -1

rm_read:
  ClearErrors
  ReadRegStr $0 HKCU "Environment" "Path"
  IfErrors rm_end
  StrCmp $0 "" rm_end

  StrCpy $5 $0 1 -1
  StrCmp $5 ";" rm_scan_ready
  StrCpy $0 "$0;"

rm_scan_ready:
  StrCpy $1 ""
  StrCpy $4 "0"

rm_loop:
  StrCmp $0 "" rm_write
  StrCpy $2 ""
  StrCpy $6 0
rm_scan:
  StrCpy $5 $0 1 $6
  StrCmp $5 "" rm_write
  StrCmp $5 ";" rm_cut
  StrCpy $2 "$2$5"
  IntOp $6 $6 + 1
  Goto rm_scan
rm_cut:
  IntOp $6 $6 + 1
  StrCpy $0 $0 "" $6
  StrCmp $2 "" rm_loop
  StrCpy $7 "$2"
  StrCpy $5 $7 1 -1
  StrCmp $5 "\" 0 rm_cmp
  StrCpy $7 $7 -1
rm_cmp:
  System::Call 'kernel32::lstrcmpiW(w r7, w r3) i.r5'
  StrCmp $5 0 rm_drop rm_keep
rm_drop:
  StrCpy $4 "1"
  Goto rm_loop
rm_keep:
  StrCmp $1 "" 0 rm_join
  StrCpy $1 "$2"
  Goto rm_loop
rm_join:
  StrCpy $1 "$1;$2"
  Goto rm_loop

rm_write:
  StrCmp $4 "1" rm_apply rm_end
rm_apply:
  StrCmp $1 "" 0 rm_set
  DeleteRegValue HKCU "Environment" "Path"
  Goto rm_broadcast
rm_set:
  ClearErrors
  WriteRegExpandStr HKCU "Environment" "Path" "$1"
rm_broadcast:
  System::Call 'user32::SendMessageTimeoutW(i 0xffff, i ${WM_SETTINGCHANGE}, i 0, w "Environment", i 2, i 5000, *i.r5)'
rm_end:
FunctionEnd
!macroend
!insertmacro ANKAR_REMOVE_PATH ""
!insertmacro ANKAR_REMOVE_PATH "un."
