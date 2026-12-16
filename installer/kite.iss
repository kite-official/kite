; Inno Setup script for Kite — per-user installation, no administrator rights.
;
; Compiled by kite-build-actions (.github/workflows/build-launcher.yml):
;
;   iscc /DMyAppVersion=<version> /DSourceDir=<repo>\dist\kite-windows-x64 ^
;        /DOutputDir=<repo>\dist /DOutputBaseFilename=KiteSetup-<version> ^
;        [/DIconFile=<repo>\dist\kite.ico] installer\kite.iss
;
; ISCC resolves relative paths against this script's directory, so SourceDir,
; OutputDir and IconFile must be absolute.
;
; The updater runs the generated setup silently:
;   KiteSetup-<version>.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS

#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "dist\kite-windows-x64"
#endif
#ifndef OutputDir
  #define OutputDir "dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "KiteSetup"
#endif

#define MyAppName "Kite"
#define MyAppPublisher "kite-official"
#define MyAppURL "https://github.com/kite-official/kite"

[Setup]
AppId={{8E3C1B7A-5F2D-4C6E-9A31-7D5B0E2F4A19}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={userpf}\Kite
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; Per-user install: no UAC prompt, everything under %LOCALAPPDATA%\Programs\Kite.
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
; The updater starts the setup while Kite is running: let Inno close it.
CloseApplications=yes
CloseApplicationsFilter=*.exe,*.dll
RestartApplications=no
UninstallDisplayName={#MyAppName}
UninstallDisplayIcon={app}\kite.exe
#ifdef IconFile
SetupIconFile={#IconFile}
#endif

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加任务："
Name: "autostart"; Description: "开机自动启动 Kite（登录后静默驻留托盘）"; GroupDescription: "附加任务："; Flags: unchecked

[Files]
Source: "{#SourceDir}\kite.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\extensions\*"; DestDir: "{app}\extensions"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\kite.exe"; IconFilename: "{app}\kite.exe"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\kite.exe"; IconFilename: "{app}\kite.exe"; Tasks: desktopicon

[Registry]
; Same value the launcher writes from 设置 → 常规 → 开机自动启动.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Kite"; ValueData: """{app}\kite.exe"" --hidden"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
; No skipifsilent: a silent update relaunches Kite after replacing the files.
Filename: "{app}\kite.exe"; Description: "启动 {#MyAppName}"; Flags: nowait postinstall
