!include "MUI2.nsh"

Name "Tuffcord"
OutFile "..\artifacts\Tuffcord-${VERSION}-windows-x86_64.exe"
InstallDir "$LOCALAPPDATA\Tuffcord"
RequestExecutionLevel user

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\tuffcord.exe"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "Install"
    SetOutPath "$INSTDIR"
    File /r "..\win-dist\*.*"

    WriteUninstaller "$INSTDIR\Uninstall.exe"

    CreateDirectory "$SMPROGRAMS\Tuffcord"
    CreateShortcut "$SMPROGRAMS\Tuffcord\Tuffcord.lnk" "$INSTDIR\tuffcord.exe" "" "$INSTDIR\tuffcord.exe" 0
    CreateShortcut "$DESKTOP\Tuffcord.lnk" "$INSTDIR\tuffcord.exe" "" "$INSTDIR\tuffcord.exe" 0

    WriteRegStr HKCU "Software\Classes\discord" "" "URL:Discord Protocol"
    WriteRegStr HKCU "Software\Classes\discord" "URL Protocol" ""
    WriteRegStr HKCU "Software\Classes\discord\shell\open\command" "" '"$INSTDIR\tuffcord.exe" "%1"'
SectionEnd

Section "Uninstall"
    RMDir /r "$SMPROGRAMS\Tuffcord"
    Delete "$DESKTOP\Tuffcord.lnk"
    RMDir /r "$INSTDIR"
SectionEnd
