; Build from repo root: makensis installer\ankar.nsi
; Writes Ankar-Setup-${VERSION}.exe in the repo root.
; Never touches %APPDATA%\ankar (install or uninstall).

!ifndef VERSION
  !define VERSION "0.1.0"
!endif

!include "MUI2.nsh"

Name "Ankar"
OutFile "..\Ankar-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\Ankar"
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar" "InstallLocation"
RequestExecutionLevel user
ShowInstDetails hide
ShowUninstDetails hide

!define MUI_ABORTWARNING
!define MUI_ICON "..\assets\ankar.ico"
!define MUI_UNICON "..\assets\ankar.ico"

!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!insertmacro MUI_UNPAGE_INSTFILES

Section "Ankar" SecMain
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
  CreateShortCut "$DESKTOP\Ankar.lnk" "$INSTDIR\ankar.exe" "" "$INSTDIR\ankar.exe" 0

  Exec '"$INSTDIR\ankar.exe"'
SectionEnd

Section "Uninstall"
  ; Do not read, write, or delete $APPDATA\ankar.

  Delete "$SMPROGRAMS\Ankar.lnk"
  Delete "$DESKTOP\Ankar.lnk"

  Delete "$INSTDIR\x64\OpenConsole.exe"
  RMDir "$INSTDIR\x64"

  Delete "$INSTDIR\ankar.exe"
  Delete "$INSTDIR\conpty.dll"
  Delete "$INSTDIR\Uninstall.exe"

  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ankar"
SectionEnd

Function CloseRunningAnkar
  nsExec::ExecToStack 'taskkill /F /IM ankar.exe'
  Pop $0
  Pop $1
FunctionEnd

Function .onInit
  Call CloseRunningAnkar
FunctionEnd