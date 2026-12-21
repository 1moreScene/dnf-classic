; 本机用户安装。卸载只删除安装清单中的文件，保留数据库、配置和日志。
Unicode true
RequestExecutionLevel user
SetCompressor zlib
!include "MUI2.nsh"
!include "x64.nsh"
!define PRODUCT "DNF Classic"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\dnf-classic-desktop"
Name "${PRODUCT}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\DNF Classic"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
ShowInstDetails show
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

; 两个程序都只提供 x64 版本。
Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "需要 64 位 Windows。"
        Abort
    ${EndIf}
FunctionEnd

Section
    SetOutPath "$INSTDIR"
    File "${BIN}\dnf-client.exe"
    File "${BIN}\dnf-server.exe"
    File "${STAGE}\LICENSE"
    File /r "${STAGE}\dnf-client"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateDirectory "$SMPROGRAMS\${PRODUCT}"
    CreateShortcut "$SMPROGRAMS\${PRODUCT}\DNF Classic.lnk" "$INSTDIR\dnf-client.exe"
    CreateShortcut "$SMPROGRAMS\${PRODUCT}\DNF Classic Server.lnk" "$INSTDIR\dnf-server.exe"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd

Section "Uninstall"
    Delete "$SMPROGRAMS\${PRODUCT}\DNF Classic.lnk"
    Delete "$SMPROGRAMS\${PRODUCT}\DNF Classic Server.lnk"
    RMDir "$SMPROGRAMS\${PRODUCT}"
    !include "${STAGE}/uninstall.nsh"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\dnf-client.exe"
    Delete "$INSTDIR\dnf-server.exe"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
