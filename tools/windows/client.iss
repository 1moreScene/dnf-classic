; 由 tools/package_windows.py 指定构建目录、输出目录和版本。
[Setup]
AppId=dnf-classic.client
AppName=DNF Classic
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}.0
DefaultDirName={localappdata}\Programs\DNF Classic
DefaultGroupName=DNF Classic
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern dynamic
UninstallDisplayIcon={app}\dnf-client.exe
Uninstallable=not VerifyPackage
CloseApplications=no
Compression=lzma2/fast
SolidCompression=yes
OutputBaseFilename=dnf-client-{#AppVersion}-windows-x64-setup

[Languages]
Name: "zhcn"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#BinDir}\dnf-client.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
; 只读取本次构建的资源暂存目录。音乐和视频单独写入，避免重复压缩。
Source: "{#AssetDir}\*"; DestDir: "{app}\dnf-client"; Excludes: "*.ogg,*.avi"; Flags: ignoreversion recursesubdirs
Source: "{#AssetDir}\Music\*.ogg"; DestDir: "{app}\dnf-client\Music"; Flags: ignoreversion nocompression
Source: "{#AssetDir}\Video\ClassChange*.avi"; DestDir: "{app}\dnf-client\Video"; Flags: ignoreversion nocompression

[Icons]
Name: "{group}\DNF Classic"; Filename: "{app}\dnf-client.exe"; WorkingDir: "{app}"; Check: not VerifyPackage
Name: "{userdesktop}\DNF Classic"; Filename: "{app}\dnf-client.exe"; WorkingDir: "{app}"; Tasks: desktopicon; Check: not VerifyPackage

[Code]
// 自动化验证仅解包至临时目录，不注册应用，也不向用户桌面写入快捷方式。
function VerifyPackage: Boolean;
begin
  Result := ExpandConstant('{param:VERIFYPACKAGE|0}') = '1';
end;
