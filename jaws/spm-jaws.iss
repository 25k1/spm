#ifndef Stage
  #error Stage must be defined
#endif
#ifndef Version
  #define Version "0.0.0"
#endif
#define AppName "Speaking Mouse for JAWS"

[Setup]
AppId={{2F6C1B8E-5A3D-4C71-9E0B-7D4A86C3F215}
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
PrivilegesRequiredOverridesAllowed=commandline
DefaultDirName={autopf}\{#AppName}
DisableDirPage=yes
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputBaseFilename=speakingMouse-jaws-v{#Version}-setup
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
FinishedLabel=Setup has installed [name] on your computer.%n%nRestart JAWS, then choose the Speaking Mouse voice profile, or press Insert+Ctrl+S and choose Speaking Mouse. The user guide is in the Start menu.

[Files]
Source: "{#Stage}\x64\spm.jls"; DestDir: "{code:DriverDir|2026}"; Check: Selected('2026') and not IsArm64; Flags: ignoreversion uninsrestartdelete
Source: "{#Stage}\arm64\spm.jls"; DestDir: "{code:DriverDir|2026}"; Check: Selected('2026') and IsArm64; Flags: ignoreversion uninsrestartdelete
Source: "{#Stage}\Speaking Mouse.vpf"; DestDir: "{code:ProfileDir|2026}"; Check: Selected('2026'); Flags: ignoreversion
Source: "{#Stage}\x64\spm.jls"; DestDir: "{code:DriverDir|2027}"; Check: Selected('2027') and not IsArm64; Flags: ignoreversion uninsrestartdelete
Source: "{#Stage}\arm64\spm.jls"; DestDir: "{code:DriverDir|2027}"; Check: Selected('2027') and IsArm64; Flags: ignoreversion uninsrestartdelete
Source: "{#Stage}\Speaking Mouse.vpf"; DestDir: "{code:ProfileDir|2027}"; Check: Selected('2027'); Flags: ignoreversion
Source: "{#Stage}\USER_GUIDE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Speaking Mouse for JAWS user guide"; Filename: "{sys}\notepad.exe"; Parameters: """{app}\USER_GUIDE.md"""

[UninstallDelete]
Type: files; Name: "{app}\install.ini"
Type: dirifempty; Name: "{app}"

[Code]
const
  SynthName = 'spm';
  SynthLongName = 'Speaking Mouse';
  SynthEndpoint = 'x64|ARM64';

var
  RecordedDirs: TArrayOfString;
  Found: TArrayOfString;
  VersionPage: TInputOptionWizardPage;

function Supported(): TArrayOfString;
begin
  SetArrayLength(Result, 2);
  Result[0] := '2026';
  Result[1] := '2027';
end;

function InList(const List, Item: String): Boolean;
begin
  Result := Pos(',' + Item + ',', ',' + List + ',') > 0;
end;

function JawsDir(const Version: String): String;
var
  Root: String;
begin
  Root := ExpandConstant('{param:JAWSPROGRAMS|}');
  if Root <> '' then
    Result := AddBackslash(Root) + Version
  else if not RegQueryStringValue(HKLM64, 'SOFTWARE\Freedom Scientific\JAWS\' + Version, 'Target', Result) then
    Result := '';
  if Result <> '' then
    Result := RemoveBackslash(Result);
end;

function SettingsDir(const Version: String): String;
var
  Root: String;
begin
  Root := ExpandConstant('{param:JAWSDATA|}');
  if Root = '' then
    Root := ExpandConstant('{commonappdata}\Freedom Scientific\JAWS');
  Result := AddBackslash(Root) + Version + '\SETTINGS';
end;

function HasJaws(const Version: String): Boolean;
begin
  Result := (JawsDir(Version) <> '') and DirExists(JawsDir(Version));
end;

function Selected(const Version: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  if VersionPage = nil then
    Exit;
  for I := 0 to GetArrayLength(Found) - 1 do
    if Found[I] = Version then
      Result := VersionPage.Values[I];
end;

function SelectedList(): String;
var
  I: Integer;
begin
  Result := '';
  for I := 0 to GetArrayLength(Found) - 1 do
    if VersionPage.Values[I] then
    begin
      if Result <> '' then
        Result := Result + ',';
      Result := Result + Found[I];
    end;
end;

function FoundList(): String;
var
  I: Integer;
begin
  Result := '';
  for I := 0 to GetArrayLength(Found) - 1 do
  begin
    if Result <> '' then
      Result := Result + ',';
    Result := Result + Found[I];
  end;
end;

function DriverDir(Param: String): String;
begin
  Result := JawsDir(Param) + '\Speech\Drivers\spm';
end;

function ProfileDir(Param: String): String;
begin
  Result := SettingsDir(Param) + '\VoiceProfiles';
end;

function JfwIni(const Version: String): String;
begin
  Result := SettingsDir(Version) + '\Init\JFW.INI';
end;

function InstallIni(): String;
begin
  Result := ExpandConstant('{app}\install.ini');
end;

procedure InsertLine(var Lines: TArrayOfString; Index: Integer; const S: String);
var
  I: Integer;
begin
  SetArrayLength(Lines, GetArrayLength(Lines) + 1);
  for I := GetArrayLength(Lines) - 1 downto Index + 1 do
    Lines[I] := Lines[I - 1];
  Lines[Index] := S;
end;

function IsSectionHeader(const S: String): Boolean;
var
  T: String;
begin
  T := Trim(S);
  Result := (Length(T) > 0) and (T[1] = '[');
end;

function FindSynthesizers(const Lines: TArrayOfString; var First, Last: Integer): Boolean;
var
  I: Integer;
begin
  First := -1;
  Last := GetArrayLength(Lines);
  for I := 0 to GetArrayLength(Lines) - 1 do
  begin
    if First < 0 then
    begin
      if CompareText(Trim(Lines[I]), '[Synthesizers]') = 0 then
        First := I;
    end
    else if IsSectionHeader(Lines[I]) then
    begin
      Last := I;
      Break;
    end;
  end;
  Result := First >= 0;
end;

function ParseSynthLine(const S: String; var N: Integer; var Key, Value: String): Boolean;
var
  P, Eq: Integer;
  Digits: String;
begin
  Result := False;
  if CompareText(Copy(S, 1, 5), 'Synth') <> 0 then
    Exit;
  P := 6;
  Digits := '';
  while (P <= Length(S)) and (S[P] >= '0') and (S[P] <= '9') do
  begin
    Digits := Digits + S[P];
    P := P + 1;
  end;
  Eq := Pos('=', S);
  if (Digits = '') or (Eq <= P) then
    Exit;
  N := StrToInt(Digits);
  Key := Copy(S, P, Eq - P);
  Value := Trim(Copy(S, Eq + 1, MaxInt));
  Result := True;
end;

function FindOurEntry(const Lines: TArrayOfString; First, Last: Integer; var MaxN: Integer): Integer;
var
  I, N: Integer;
  Key, Value: String;
begin
  Result := 0;
  MaxN := 0;
  for I := First + 1 to Last - 1 do
    if ParseSynthLine(Lines[I], N, Key, Value) then
    begin
      if N > MaxN then
        MaxN := N;
      if (CompareText(Key, 'Driver') = 0) and (CompareText(Value, SynthName) = 0) then
        Result := N;
    end;
end;

function SaveIni(const Ini: String; const Lines: TArrayOfString): Boolean;
begin
  FileCopy(Ini, Ini + '.bak-spm-' + GetDateTimeString('yyyymmdd-hhnnss', #0, #0), False);
  Result := SaveStringsToFile(Ini, Lines, False);
  if not Result then
    Log('Cannot write ' + Ini);
end;

procedure RegisterSynth(const Version: String);
var
  Ini, Key, Value: String;
  Lines: TArrayOfString;
  First, Last, I, N, MaxN, Ours, At: Integer;
begin
  Ini := JfwIni(Version);
  if not LoadStringsFromFile(Ini, Lines) then
  begin
    Log('JFW.INI not found: ' + Ini);
    SuppressibleMsgBox('Speaking Mouse was installed into JAWS ' + Version + ', but its settings file was not found:' + #13#10 + Ini + #13#10#13#10 +
      'Start JAWS ' + Version + ' once and run this setup again.', mbError, MB_OK, IDOK);
    Exit;
  end;
  if not FindSynthesizers(Lines, First, Last) then
  begin
    InsertLine(Lines, GetArrayLength(Lines), '[Synthesizers]');
    First := GetArrayLength(Lines) - 1;
    Last := GetArrayLength(Lines);
  end;
  Ours := FindOurEntry(Lines, First, Last, MaxN);
  if Ours > 0 then
  begin
    for I := First + 1 to Last - 1 do
      if ParseSynthLine(Lines[I], N, Key, Value) and (N = Ours) and (CompareText(Key, 'UseEndpoint') = 0) then
      begin
        Log(Format('JAWS %s already has Speaking Mouse as Synth%d', [Version, Ours]));
        Exit;
      end;
    for I := First + 1 to Last - 1 do
      if ParseSynthLine(Lines[I], N, Key, Value) and (N = Ours) and (CompareText(Key, 'Driver') = 0) then
      begin
        InsertLine(Lines, I + 1, Format('Synth%dUseEndpoint=%s', [Ours, SynthEndpoint]));
        Break;
      end;
  end
  else
  begin
    Ours := MaxN + 1;
    At := Last;
    while (At - 1 > First) and (Trim(Lines[At - 1]) = '') do
      At := At - 1;
    InsertLine(Lines, At, Format('Synth%dName=%s', [Ours, SynthName]));
    InsertLine(Lines, At + 1, Format('Synth%dLongName=%s', [Ours, SynthLongName]));
    InsertLine(Lines, At + 2, Format('Synth%dDriver=%s', [Ours, SynthName]));
    InsertLine(Lines, At + 3, Format('Synth%dUseEndpoint=%s', [Ours, SynthEndpoint]));
  end;
  if SaveIni(Ini, Lines) then
    Log(Format('JAWS %s: Speaking Mouse is Synth%d', [Version, Ours]));
end;

procedure UnregisterSynth(const Ini: String);
var
  Lines, Kept: TArrayOfString;
  First, Last, I, N, MaxN, Ours: Integer;
  Key, Value, S: String;
begin
  if not LoadStringsFromFile(Ini, Lines) or not FindSynthesizers(Lines, First, Last) then
    Exit;
  Ours := FindOurEntry(Lines, First, Last, MaxN);
  if Ours = 0 then
    Exit;
  SetArrayLength(Kept, 0);
  for I := 0 to GetArrayLength(Lines) - 1 do
  begin
    S := Lines[I];
    if (I > First) and (I < Last) and ParseSynthLine(S, N, Key, Value) then
    begin
      if N = Ours then
        Continue;
      if N > Ours then
        S := Format('Synth%d%s=%s', [N - 1, Key, Copy(S, Pos('=', S) + 1, MaxInt)]);
    end;
    InsertLine(Kept, GetArrayLength(Kept), S);
  end;
  if SaveIni(Ini, Kept) then
    Log(Format('Removed Speaking Mouse (Synth%d) from %s', [Ours, Ini]));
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
  if FindFirst(Dir + '\spm.jls.old-*', Found) then
  begin
    repeat
      if not DeleteFile(Dir + '\' + Found.Name) and AtRestart then
        RestartReplace(Dir + '\' + Found.Name, '');
    until not FindNext(Found);
    FindClose(Found);
  end;
end;

procedure RemoveFromVersion(const Version: String);
var
  Dir, Ini: String;
begin
  Dir := GetIniString('Install', 'DriverDir' + Version, '', InstallIni());
  Ini := GetIniString('Install', 'JfwIni' + Version, '', InstallIni());
  if Dir <> '' then
  begin
    MoveAside(Dir + '\spm.jls');
    DeleteOld(Dir, True);
    RemoveDir(Dir);
  end;
  if Ini <> '' then
  begin
    DeleteFile(ExtractFileDir(ExtractFileDir(Ini)) + '\VoiceProfiles\Speaking Mouse.vpf');
    UnregisterSynth(Ini);
  end;
  DeleteIniEntry('Install', 'DriverDir' + Version, InstallIni());
  DeleteIniEntry('Install', 'JfwIni' + Version, InstallIni());
  Log('Removed Speaking Mouse from JAWS ' + Version);
end;

function InitializeSetup(): Boolean;
var
  Versions: TArrayOfString;
  Asked: String;
  I, Chosen: Integer;
begin
  Versions := Supported();
  SetArrayLength(Found, 0);
  for I := 0 to GetArrayLength(Versions) - 1 do
    if HasJaws(Versions[I]) then
      InsertLine(Found, GetArrayLength(Found), Versions[I]);
  Result := GetArrayLength(Found) > 0;
  if not Result then
  begin
    SuppressibleMsgBox('Neither JAWS 2026 nor JAWS 2027 was found on this computer.' + #13#10#13#10 +
      'Install JAWS first, then run this setup again.', mbCriticalError, MB_OK, IDOK);
    Exit;
  end;
  Asked := ExpandConstant('{param:JAWSVERSIONS|}');
  if Asked <> '' then
  begin
    Chosen := 0;
    for I := 0 to GetArrayLength(Found) - 1 do
      if InList(Asked, Found[I]) then
        Chosen := Chosen + 1;
    Result := Chosen > 0;
    if not Result then
      SuppressibleMsgBox('None of the JAWS versions ' + Asked + ' was found on this computer; found: ' + FoundList() + '.',
        mbCriticalError, MB_OK, IDOK);
  end;
end;

procedure InitializeWizard();
var
  I, Chosen: Integer;
  Asked, Before, Known: String;
begin
  VersionPage := CreateInputOptionPage(wpWelcome, 'JAWS versions', 'Which JAWS versions should speak with Speaking Mouse?',
    'Setup installs Speaking Mouse into the JAWS versions checked below. Clear a version to leave it out; ' +
    'if Speaking Mouse is installed there already, setup removes it from that version.', False, False);
  Asked := ExpandConstant('{param:JAWSVERSIONS|}');
  Before := GetPreviousData('Versions', '');
  Known := GetPreviousData('FoundVersions', '');
  Chosen := 0;
  for I := 0 to GetArrayLength(Found) - 1 do
  begin
    VersionPage.Add('JAWS ' + Found[I]);
    if Asked <> '' then
      VersionPage.Values[I] := InList(Asked, Found[I])
    else
      VersionPage.Values[I] := (Before = '') or InList(Before, Found[I]) or not InList(Known, Found[I]);
    if VersionPage.Values[I] then
      Chosen := Chosen + 1;
  end;
  if Chosen = 0 then
    for I := 0 to GetArrayLength(Found) - 1 do
      VersionPage.Values[I] := True;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = VersionPage.ID) and (SelectedList() = '') then
  begin
    MsgBox('Check at least 1 JAWS version.', mbError, MB_OK);
    Result := False;
  end;
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'Versions', SelectedList());
  SetPreviousData(PreviousDataKey, 'FoundVersions', FoundList());
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Versions: TArrayOfString;
  I: Integer;
  Before: String;
begin
  Versions := Supported();
  if CurStep = ssInstall then
  begin
    Before := GetIniString('Install', 'Versions', '', InstallIni());
    for I := 0 to GetArrayLength(Versions) - 1 do
      if Selected(Versions[I]) then
      begin
        DeleteOld(DriverDir(Versions[I]), False);
        MoveAside(DriverDir(Versions[I]) + '\spm.jls');
      end
      else if InList(Before, Versions[I]) then
        RemoveFromVersion(Versions[I]);
  end
  else if CurStep = ssPostInstall then
  begin
    for I := 0 to GetArrayLength(Versions) - 1 do
      if Selected(Versions[I]) then
      begin
        RegisterSynth(Versions[I]);
        SetIniString('Install', 'JfwIni' + Versions[I], JfwIni(Versions[I]), InstallIni());
        SetIniString('Install', 'DriverDir' + Versions[I], DriverDir(Versions[I]), InstallIni());
      end;
    SetIniString('Install', 'Versions', SelectedList(), InstallIni());
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Versions: TArrayOfString;
  I: Integer;
  Ini, Dir: String;
begin
  Versions := Supported();
  if CurUninstallStep = usUninstall then
  begin
    SetArrayLength(RecordedDirs, 0);
    for I := 0 to GetArrayLength(Versions) - 1 do
    begin
      Ini := GetIniString('Install', 'JfwIni' + Versions[I], '', InstallIni());
      if Ini <> '' then
        UnregisterSynth(Ini);
      Dir := GetIniString('Install', 'DriverDir' + Versions[I], '', InstallIni());
      if Dir <> '' then
        InsertLine(RecordedDirs, GetArrayLength(RecordedDirs), Dir);
    end;
  end
  else if CurUninstallStep = usPostUninstall then
  begin
    for I := 0 to GetArrayLength(RecordedDirs) - 1 do
    begin
      DeleteOld(RecordedDirs[I], True);
      RemoveDir(RecordedDirs[I]);
    end;
  end;
end;
