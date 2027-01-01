; The Windows installer: for the current user, without administrator rights. It installs
; to the same place as install.ps1, so either can update the other.
; package.ps1 builds it: ISCC /DVersion=<version> /DFiles=<folder with the release>
#define Name "g815"
#define Site "https://github.com/maxenko/g815"

[Setup]
AppId={{7C1B0B0E-6C0F-4C7C-9B6D-2A8E5D0F8150}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name}
AppPublisher=maxenko
AppPublisherURL={#Site}
AppSupportURL={#Site}/issues
VersionInfoVersion={#Version}
VersionInfoDescription=Lights and side keys for the Logitech G815
DefaultDirName={localappdata}\g815
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableDirPage=yes
DisableProgramGroupPage=yes
LicenseFile={#Files}\LICENSE
SetupIconFile=designer\icon.ico
UninstallDisplayIcon={app}\g815-designer.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=dist
OutputBaseFilename=g815-{#Version}-setup
; An open designer is closed, which keeps what is being edited.
CloseApplications=yes
RestartApplications=no

[Files]
Source: "{#Files}\*.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\AGENTS.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
; What belongs to the user is never replaced or removed.
Source: "{#Files}\g815.toml"; DestDir: "{app}"; Flags: onlyifdoesntexist uninsneveruninstall
Source: "{#Files}\themes\*"; DestDir: "{app}\themes"; Flags: onlyifdoesntexist uninsneveruninstall; Check: HadNoThemes

[Icons]
Name: "{userprograms}\G815 Designer"; Filename: "{app}\g815-designer.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "g815"; ValueData: """{app}\g815d.exe"""; Flags: uninsdeletevalue

[Run]
Filename: "{app}\g815d.exe"; Flags: nowait
Filename: "{app}\g815-designer.exe"; Description: "Open G815 Designer"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\g815.log"
; The designer's browser cache.
Type: filesandordirs; Name: "{app}\webview"

[Code]
var
  NoThemes: Boolean;

// Some themes to start with, unless there is a themes folder, even an empty one.
function HadNoThemes: Boolean;
begin
  Result := NoThemes;
end;

function IsInUse(const Path: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(Path) then
    exit;
  try
    Stream := TFileStream.Create(Path, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

// Ask g815d to hand control back to the keyboard, and wait until it has.
function StopService: Boolean;
var
  Code, Tries: Integer;
begin
  if FileExists(ExpandConstant('{app}\g815.exe')) then
    Exec(ExpandConstant('{app}\g815.exe'), 'stop', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Tries := 0;
  while IsInUse(ExpandConstant('{app}\g815d.exe')) and (Tries < 50) do
  begin
    Sleep(100);
    Tries := Tries + 1;
  end;
  Result := Tries < 50;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  NoThemes := not DirExists(ExpandConstant('{app}\themes'));
  Result := '';
  if not StopService then
    Result := 'The running copy of g815d did not stop. Sign out and in again, then try once more.';
end;

function InitializeUninstall: Boolean;
begin
  Result := StopService;
  if not Result then
    SuppressibleMsgBox('The running copy of g815d did not stop. Sign out and in again, then try once more.', mbError, MB_OK, IDOK);
end;
