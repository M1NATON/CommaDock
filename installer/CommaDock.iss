#ifndef PayloadDir
  #error "Pass /DPayloadDir=<verified payload directory>"
#endif
#ifndef OutputDir
  #error "Pass /DOutputDir=<output directory>"
#endif
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{2027EF54-1A18-4AB6-9789-7F5CA21D3486}
AppName=CommaDock
AppVersion={#AppVersion}
AppPublisher=M1NATON
AppPublisherURL=https://github.com/M1NATON/CommaDock
AppSupportURL=https://github.com/M1NATON/CommaDock/issues
AppUpdatesURL=https://github.com/M1NATON/CommaDock/releases
DefaultDirName={localappdata}\Programs\CommaDock
DefaultGroupName=CommaDock
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
SetupArchitecture=x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.19041
OutputDir={#OutputDir}
OutputBaseFilename=CommaDock-Setup-{#AppVersion}-x64
SetupIconFile=..\app\assets\brand.ico
UninstallDisplayIcon={app}\CommaDock.exe
Compression=lzma2/fast
SolidCompression=yes
CompressionThreads=1
WizardStyle=modern
AppMutex=Local\CommaDock.Instance.v1
CloseApplications=no
RestartApplications=no
VersionInfoCompany=M1NATON
VersionInfoDescription=CommaDock offline writing toolbar setup
VersionInfoVersion={#AppVersion}
VersionInfoProductName=CommaDock
VersionInfoProductVersion={#AppVersion}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\CommaDock"; Filename: "{app}\CommaDock.exe"; Parameters: "--settings"; WorkingDir: "{app}"
Name: "{group}\{cm:UninstallProgram,CommaDock}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\CommaDock"; Filename: "{app}\CommaDock.exe"; Parameters: "--settings"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\CommaDock.exe"; Parameters: "--settings"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,CommaDock}"; Flags: nowait postinstall skipifsilent runasoriginaluser
