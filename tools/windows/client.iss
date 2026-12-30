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
; 仅收录运行资源，不带开发机的键位、账号配置、锁文件和异常回归包。
Source: "..\..\dnf-client\*.json"; DestDir: "{app}\dnf-client"; Flags: ignoreversion
Source: "..\..\dnf-client\audio.xml"; DestDir: "{app}\dnf-client"; Flags: ignoreversion
Source: "..\..\dnf-client\Script.pvf"; DestDir: "{app}\dnf-client"; Flags: ignoreversion
Source: "..\..\dnf-client\ChannelScript.pvf"; DestDir: "{app}\dnf-client"; Flags: ignoreversion
Source: "..\..\dnf-client\native\*.str"; DestDir: "{app}\dnf-client\native"; Flags: ignoreversion
Source: "..\..\dnf-client\native\*.json"; DestDir: "{app}\dnf-client\native"; Flags: ignoreversion
Source: "..\..\dnf-client\Strings\*.txt"; DestDir: "{app}\dnf-client\Strings"; Flags: ignoreversion
Source: "..\..\dnf-client\Fonts\*.ttf"; DestDir: "{app}\dnf-client\Fonts"; Flags: ignoreversion
Source: "..\..\dnf-client\Fonts\*.ttc"; DestDir: "{app}\dnf-client\Fonts"; Flags: ignoreversion
Source: "..\..\dnf-client\Fonts\*.otf"; DestDir: "{app}\dnf-client\Fonts"; Flags: ignoreversion
Source: "..\..\dnf-client\ImagePacks2\*.npk"; DestDir: "{app}\dnf-client\ImagePacks2"; Flags: ignoreversion
Source: "..\..\dnf-client\SoundPacks\*.npk"; DestDir: "{app}\dnf-client\SoundPacks"; Flags: ignoreversion
Source: "..\..\dnf-client\Music\*.ogg"; DestDir: "{app}\dnf-client\Music"; Flags: ignoreversion nocompression
Source: "..\..\dnf-client\Video\ClassChange*.avi"; DestDir: "{app}\dnf-client\Video"; Flags: ignoreversion nocompression

[Icons]
Name: "{group}\DNF Classic"; Filename: "{app}\dnf-client.exe"; WorkingDir: "{app}"; Check: not VerifyPackage
Name: "{userdesktop}\DNF Classic"; Filename: "{app}\dnf-client.exe"; WorkingDir: "{app}"; Tasks: desktopicon; Check: not VerifyPackage

[Code]
// 自动化验证仅解包至临时目录，不注册应用，也不向用户桌面写入快捷方式。
function VerifyPackage: Boolean;
begin
  Result := ExpandConstant('{param:VERIFYPACKAGE|0}') = '1';
end;
