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
#ifdef PublicBuild
InfoBeforeFile=PUBLIC_INSTALL_NOTE.txt
#endif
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
#ifdef PublicBuild
Source: "https://huggingface.co/ekhodzitsky/rupunct-small-onnx/resolve/c4a35be7e4a413cdfb08427db75b621b571569c9/config.json"; DestDir: "{app}\models\rupunct"; DestName: "config.json"; Hash: "6924a8cf41ec2bd3a3aa73a387ae0ccd0aed253ec7cac4d2f53c7d27440891eb"; ExternalSize: 2527; Flags: external download ignoreversion
Source: "https://huggingface.co/ekhodzitsky/rupunct-small-onnx/resolve/c4a35be7e4a413cdfb08427db75b621b571569c9/rupunct_small_int8.onnx"; DestDir: "{app}\models\rupunct"; DestName: "rupunct_small_int8.onnx"; Hash: "b105da023474d98aa13ba18953ae67b04b17bd0595034bc06030c17536893933"; ExternalSize: 29259673; Flags: external download ignoreversion
Source: "https://huggingface.co/ekhodzitsky/rupunct-small-onnx/resolve/c4a35be7e4a413cdfb08427db75b621b571569c9/tokenizer.json"; DestDir: "{app}\models\rupunct"; DestName: "tokenizer.json"; Hash: "7ca617388c2092a3a84272025c52bbf3c6db0aee225c0351186295c0b5d3ddc6"; ExternalSize: 2413439; Flags: external download ignoreversion
#endif

[Icons]
Name: "{group}\CommaDock"; Filename: "{app}\CommaDock.exe"; Parameters: "--settings"; WorkingDir: "{app}"
Name: "{group}\{cm:UninstallProgram,CommaDock}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\CommaDock"; Filename: "{app}\CommaDock.exe"; Parameters: "--settings"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\CommaDock.exe"; Parameters: "--settings"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,CommaDock}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\CommaDock.exe"; WorkingDir: "{app}"; Flags: nowait; Check: IsUpdater

[Code]
function CompareVersion(A, B: String): Integer;
var
  PA, PB: Integer;
  NA, NB: Integer;
  SA, SB: String;
begin
  Result := 0;
  while (Result = 0) and ((A <> '') or (B <> '')) do
  begin
    PA := Pos('.', A);
    if PA > 0 then begin SA := Copy(A, 1, PA - 1); A := Copy(A, PA + 1, Length(A)); end
    else begin SA := A; A := ''; end;
    PB := Pos('.', B);
    if PB > 0 then begin SB := Copy(B, 1, PB - 1); B := Copy(B, PB + 1, Length(B)); end
    else begin SB := B; B := ''; end;
    NA := StrToIntDef(SA, 0);
    NB := StrToIntDef(SB, 0);
    if NA < NB then Result := -1
    else if NA > NB then Result := 1;
  end;
end;

function IsUpdater: Boolean;
begin
  Result := Pos('/UPDATER=1', Uppercase(GetCmdTail)) > 0;
end;

function InitializeSetup(): Boolean;
var
  Installed: String;
  Waited: Integer;
begin
  Result := True;
  if IsUpdater then
    for Waited := 1 to 100 do
    begin
      if not CheckForMutexes('Local\CommaDock.Instance.v1') then Break;
      Sleep(100);
    end;
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{2027EF54-1A18-4AB6-9789-7F5CA21D3486}_is1', 'DisplayVersion', Installed) then
  begin
    if CompareVersion(Installed, '{#AppVersion}') > 0 then
    begin
      SuppressibleMsgBox('CommaDock ' + Installed + ' is already installed. This setup contains an older version ({#AppVersion}) and will not downgrade it.', mbError, MB_OK, MB_OK);
      Result := False;
    end;
  end;
end;
