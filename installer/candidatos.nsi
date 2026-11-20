; Instalador alternativo (NSIS), usado para gerar o setup a partir do Linux.
; Uso: makensis -DVERSION=0.1.0 -DEXE=caminho/candidatos.exe installer/candidatos.nsi
Unicode true
!include "MUI2.nsh"

Name "Candidatos"
OutFile "..\dist\Candidatos-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\Candidatos"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\candidatos.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"

Section "Candidatos"
  SetOutPath "$INSTDIR"
  File "/oname=candidatos.exe" "${EXE}"
  WriteUninstaller "$INSTDIR\Desinstalar.exe"
  CreateShortcut "$SMPROGRAMS\Candidatos.lnk" "$INSTDIR\candidatos.exe"
  CreateShortcut "$DESKTOP\Candidatos.lnk" "$INSTDIR\candidatos.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Candidatos" "DisplayName" "Candidatos"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Candidatos" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Candidatos" "UninstallString" '"$INSTDIR\Desinstalar.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Candidatos" "DisplayIcon" "$INSTDIR\candidatos.exe"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\candidatos.exe"
  Delete "$INSTDIR\Desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Candidatos.lnk"
  Delete "$DESKTOP\Candidatos.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Candidatos"
SectionEnd
