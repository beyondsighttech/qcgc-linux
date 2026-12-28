; Inno Setup 6 installer script for QuentinC Gameroom (qcgc-wx) on Windows x64.
; Built on GitHub Actions `windows-latest` via:
;   ISCC.exe /DAppVersion=0.1.0-alpha.4 packaging\windows\qcgc-setup.iss

#ifndef AppVersion
  #define AppVersion "0.1.0-alpha.5"
#endif

#define AppName "QuentinC Gameroom (qcgc-wx)"
#define AppPublisher "BeyondSight Tech"
#define AppURL "https://github.com/beyondsighttech/qcgc-linux"
#define AppExeName "qcgc-wx.exe"

[Setup]
AppId={{8E5F8A3B-52D4-47F2-9D1C-6B87A40E21C9}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\QuentinC Gameroom
DefaultGroupName=QuentinC Gameroom
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=qcgc-setup-v{#AppVersion}-windows-x86_64
SetupIconFile=..\..\assets\logo.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes
RestartApplications=no
DisableWelcomePage=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\dist\win-stage\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
