
!include MUI2.nsh
!define MUI_ABORTWARNING

Name "Personal OS"
OutFile "Personal_OS_1.1.0_Setup.exe"
InstallDir "$LOCALAPPDATA\Personal OS"
RequestExecutionLevel user

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "Install"
  SetOutPath "$INSTDIR"
  File "..\..\Personal OS.exe"
  CreateShortcut "$SMPROGRAMS\Personal OS.lnk" "$INSTDIR\Personal OS.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\Personal OS.exe"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$SMPROGRAMS\Personal OS.lnk"
  RMDir /r "$INSTDIR"
SectionEnd
