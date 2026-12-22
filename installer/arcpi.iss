#define AppName "ArcPi"
#define AppVersion "0.1.0"
#define AppPublisher "ArcPi"
#define AppExeName "arcpi.exe"

[Setup]
AppId={{7B3E4C2A-9D1F-4E6B-A5C8-2F0D8B7E1A34}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\ArcPi
DefaultGroupName=ArcPi
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=ArcPi-Setup-{#AppVersion}-x64
SetupIconFile=..\assets\arcpi.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
VersionInfoVersion=0.1.0.0
VersionInfoProductName=ArcPi
VersionInfoProductVersion=0.1.0
VersionInfoDescription=ArcPi Setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "runtime\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\ArcPi"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\ArcPi"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,ArcPi}"; Flags: nowait postinstall skipifsilent
