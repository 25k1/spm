#ifndef Stage
  #error Stage must be defined
#endif
#ifndef Version
  #define Version "0.0.0"
#endif
#define AppName "Speaking Mouse for SAPI 5"

[Setup]
AppId={{FE25AF6B-A0A3-4FF5-8904-061764D0B2BD}
AppName={#AppName}
AppVersion={#Version}
AppVerName={#AppName} {#Version}
AppPublisher=spmnative
VersionInfoVersion={#Version}
VersionInfoDescription={#AppName} setup
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
PrivilegesRequired=admin
DefaultDirName={autopf}\{#AppName}
DisableDirPage=yes
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputBaseFilename=speakingMouse-sapi-v{#Version}-setup
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no
RestartApplications=no
UninstallDisplayName={#AppName}
SetupLogging=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Messages]
FinishedLabel=Setup has installed [name] on your computer.%n%nRestart the programs that should speak with the voices, such as NVDA, then choose a Speaking Mouse voice. The user guide is in the Start menu.

[Files]
Source: "{#Stage}\x64\spmsapi.dll"; DestDir: "{app}\x64"; Check: not IsArm64; Flags: ignoreversion uninsrestartdelete
Source: "{#Stage}\arm64\spmsapi.dll"; DestDir: "{app}\arm64"; Check: IsArm64; Flags: ignoreversion uninsrestartdelete
Source: "{#Stage}\x86\spmsapi.dll"; DestDir: "{app}\x86"; Flags: ignoreversion uninsrestartdelete
Source: "{#Stage}\USER_GUIDE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Speaking Mouse for SAPI 5 user guide"; Filename: "{sys}\notepad.exe"; Parameters: """{app}\USER_GUIDE.md"""

[UninstallDelete]
Type: dirifempty; Name: "{app}\x64"
Type: dirifempty; Name: "{app}\arm64"
Type: dirifempty; Name: "{app}\x86"
Type: dirifempty; Name: "{app}"

[Code]
function Architectures(): TArrayOfString;
begin
  SetArrayLength(Result, 2);
  if IsArm64 then
    Result[0] := 'arm64'
  else
    Result[0] := 'x64';
  Result[1] := 'x86';
end;

function DllDir(const Architecture: String): String;
begin
  Result := ExpandConstant('{app}\') + Architecture;
end;

function DllPath(const Architecture: String): String;
begin
  Result := DllDir(Architecture) + '\spmsapi.dll';
end;

function Registrar(const Architecture: String): String;
begin
  if Architecture = 'x86' then
    Result := ExpandConstant('{syswow64}\regsvr32.exe')
  else
    Result := ExpandConstant('{sys}\regsvr32.exe');
end;

function Registered(const Architecture, Options: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(Registrar(Architecture), Options + '/s "' + DllPath(Architecture) + '"', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
  if Result then
    Log('regsvr32 ' + Options + 'done for ' + DllPath(Architecture))
  else
    Log('regsvr32 ' + Options + 'failed for ' + DllPath(Architecture) + ' with ' + IntToStr(Code));
end;

procedure MoveAside(const FileName: String);
begin
  if FileExists(FileName) and not DeleteFile(FileName) then
    if RenameFile(FileName, FileName + '.old-' + GetDateTimeString('yyyymmddhhnnss', #0, #0)) then
      Log('In use, moved aside: ' + FileName)
    else
      Log('In use and cannot be moved: ' + FileName);
end;

procedure DeleteOld(const Dir: String; AtRestart: Boolean);
var
  Found: TFindRec;
begin
  if FindFirst(Dir + '\spmsapi.dll.old-*', Found) then
  begin
    repeat
      if not DeleteFile(Dir + '\' + Found.Name) and AtRestart then
        RestartReplace(Dir + '\' + Found.Name, '');
    until not FindNext(Found);
    FindClose(Found);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Each: TArrayOfString;
  I: Integer;
begin
  Each := Architectures();
  for I := 0 to GetArrayLength(Each) - 1 do
  begin
    if CurStep = ssInstall then
    begin
      DeleteOld(DllDir(Each[I]), False);
      MoveAside(DllPath(Each[I]));
    end
    else if CurStep = ssPostInstall then
    begin
      if not Registered(Each[I], '') then
        SuppressibleMsgBox('The ' + Each[I] + ' voices could not be registered. The setup log has the details.', mbError, MB_OK, IDOK);
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Each: TArrayOfString;
  I: Integer;
begin
  Each := Architectures();
  for I := 0 to GetArrayLength(Each) - 1 do
  begin
    if (CurUninstallStep = usUninstall) and FileExists(DllPath(Each[I])) then
      Registered(Each[I], '/u ')
    else if CurUninstallStep = usPostUninstall then
    begin
      DeleteOld(DllDir(Each[I]), True);
      RemoveDir(DllDir(Each[I]));
    end;
  end;
  if CurUninstallStep = usPostUninstall then
    RemoveDir(ExpandConstant('{app}'));
end;
