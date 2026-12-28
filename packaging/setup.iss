#ifndef MyAppVersion
  #define MyAppVersion "0.5.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\setup"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "DynamicIsland-v0.5.0-x64-Setup"
#endif

[Setup]
AppId={{9B7C5E4D-2F6A-4A1E-B8C3-7D4E5F6A1B2C}
AppName=Dynamic Island（灵动岛）
AppVersion={#MyAppVersion}
AppPublisher=KumoPixel Studio
AppPublisherURL=https://github.com/kumopixel-studio/dynamic-island
AppSupportURL=https://github.com/kumopixel-studio/dynamic-island/issues
AppUpdatesURL=https://github.com/kumopixel-studio/dynamic-island/releases
DefaultDirName={localappdata}\Programs\DynamicIsland
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\dynamic-island.exe
UninstallDisplayName=Dynamic Island（灵动岛）
CloseApplications=force
CloseApplicationsFilter=dynamic-island.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
VersionInfoVersion={#MyAppVersion}.0
VersionInfoCompany=KumoPixel Studio
VersionInfoProductName=Dynamic Island
VersionInfoDescription=Dynamic Island Setup Installer

[Languages]
#ifdef ChineseIsl
Name: "chinesesimplified"; MessagesFile: "{#ChineseIsl}"
#endif
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加选项:"
Name: "autostart"; Description: "开机自动启动灵动岛"; GroupDescription: "附加选项:"
Name: "firewall"; Description: "配置局域网手机同步防火墙规则（仅专用网络 TCP 19420 / UDP 19421）"; GroupDescription: "附加选项:"

[Files]
Source: "{#SourceDir}\dynamic-island.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\DynamicIsland.msix"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\DynamicIsland-Dev.cer"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\setup-helper.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.zh-CN.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Dynamic Island（灵动岛）"; Filename: "{app}\dynamic-island.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\灵动岛"; Filename: "{app}\dynamic-island.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "DynamicIsland"; ValueData: """{app}\dynamic-island.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\setup-helper.ps1"" -Action InstallAdmin -InstallDir ""{app}"" -ConfigureFirewall"; Flags: runhidden waituntilterminated; Tasks: firewall
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\setup-helper.ps1"" -Action InstallAdmin -InstallDir ""{app}"""; Flags: runhidden waituntilterminated; Tasks: not firewall
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\setup-helper.ps1"" -Action InstallUser -InstallDir ""{app}"""; Flags: runhidden waituntilterminated runasoriginaluser
Filename: "{app}\dynamic-island.exe"; Description: "立即启动 Dynamic Island（灵动岛）"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\setup-helper.ps1"" -Action UninstallUser -InstallDir ""{app}"""; Flags: runhidden waituntilterminated runasoriginaluser; RunOnceId: "RemoveAppx"
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\setup-helper.ps1"" -Action UninstallAdmin -InstallDir ""{app}"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveFw"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec('taskkill.exe', '/IM dynamic-island.exe /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;
