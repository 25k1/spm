param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Stage
)
$ErrorActionPreference = 'Stop'
$Setup = (Resolve-Path $Setup).Path
$Stage = (Resolve-Path $Stage).Path
$ansi = [Text.Encoding]::Default
$failures = 0
function Check([bool]$ok, [string]$what) {
    if ($ok) { Write-Output "ok   $what" } else { Write-Output "FAIL $what"; $script:failures++ }
}

Add-Type -Namespace Native -Name Kernel32 -MemberDefinition @'
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern IntPtr LoadLibraryExW(string path, IntPtr file, uint flags);
[DllImport("kernel32.dll")] public static extern bool FreeLibrary(IntPtr module);
'@

$root = Join-Path ([IO.Path]::GetTempPath()) "spm_jaws_installer_test_$PID"
if (Test-Path $root) { Remove-Item $root -Recurse -Force }
$programs = Join-Path $root 'programs'
$data = Join-Path $root 'data'
$app = Join-Path $root 'app'
function Driver([string]$v) { Join-Path $programs "$v\Speech\Drivers\spm" }
function Ini([string]$v) { Join-Path $data "$v\SETTINGS\Init\JFW.INI" }
function VoiceProfile([string]$v) { Join-Path $data "$v\SETTINGS\VoiceProfiles\Speaking Mouse.vpf" }
function Lines([string]$v) { [IO.File]::ReadAllLines((Ini $v), $ansi) }
function Same([string[]]$a, [string[]]$b) { ($a -join "`n") -ceq ($b -join "`n") }
function Hash([string]$path) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }

$before2026 = @(
    '[Options]', 'Foo=1', '[Synthesizers]',
    'Synth1Name=eloq', 'Synth1LongName=Eloquence Software', 'Synth1Driver=eloq', 'Synth1UseEndpoint=x64|ARM64',
    'Synth2Name=spm', 'Synth2LongName=Speaking Mouse', 'Synth2Driver=spm',
    'Synth3Name=SAPI 5X', 'Synth3LongName=SAPI 5', 'Synth3Driver=sapi5x',
    '', '[Other]', 'Bar=2')
$after2026 = @(
    '[Options]', 'Foo=1', '[Synthesizers]',
    'Synth1Name=eloq', 'Synth1LongName=Eloquence Software', 'Synth1Driver=eloq', 'Synth1UseEndpoint=x64|ARM64',
    'Synth2Name=SAPI 5X', 'Synth2LongName=SAPI 5', 'Synth2Driver=sapi5x',
    '', '[Other]', 'Bar=2')
$before2027 = @('[Synthesizers]', 'Synth1Name=eloq', 'Synth1LongName=Eloquence Software', 'Synth1Driver=eloq', '', '[Braille]', 'X=1')
foreach ($v in '2026', '2027') {
    New-Item -ItemType Directory -Force (Join-Path $programs "$v\Speech\Drivers"), (Split-Path (Ini $v)), (Split-Path (VoiceProfile $v)) | Out-Null
}
[IO.File]::WriteAllLines((Ini '2026'), $before2026, $ansi)
[IO.File]::WriteAllLines((Ini '2027'), $before2027, $ansi)

function Run-Setup([string]$programRoot = $programs, [string[]]$extra = @()) {
    $log = Join-Path $root "setup-$(Get-Random).log"
    $arguments = @(
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', "/LOG=`"$log`"", "/DIR=`"$app`"",
        "/JAWSPROGRAMS=`"$programRoot`"", "/JAWSDATA=`"$data`"") + $extra
    $p = Start-Process $Setup -Wait -PassThru -ArgumentList $arguments
    if ($p.ExitCode -ne 0 -and (Test-Path $log)) { Get-Content $log | Select-Object -Last 5 | ForEach-Object { Write-Host "  | $_" } }
    return $p.ExitCode
}
function Run-Uninstall {
    $uninstaller = Join-Path $app 'unins000.exe'
    Start-Process $uninstaller -Wait -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    for ($i = 0; $i -lt 100 -and (Test-Path $uninstaller); $i++) { Start-Sleep -Milliseconds 200 }
}

$driverHash = Hash (Join-Path $Stage 'x64\spm.jls')
Check ((Run-Setup) -eq 0) 'setup exits with 0'
foreach ($v in '2026', '2027') {
    Check ((Hash (Join-Path (Driver $v) 'spm.jls')) -eq $driverHash) "JAWS ${v}: the x64 driver is installed"
    Check ((Hash (VoiceProfile $v)) -eq (Hash (Join-Path $Stage 'Speaking Mouse.vpf'))) "JAWS ${v}: the voice profile is installed"
    Check ((Get-ChildItem (Split-Path (Ini $v)) -Filter 'JFW.INI.bak-spm-*').Count -eq 1) "JAWS ${v}: JFW.INI is backed up"
}
foreach ($f in 'USER_GUIDE.md', 'install.ini', 'unins000.exe') { Check (Test-Path (Join-Path $app $f)) "installed $f" }
Check ((Get-ChildItem (Join-Path $app 'licenses') -Recurse -File).Count -gt 10) 'installed the licenses'
$lines = Lines '2026'
Check (($lines | Where-Object { $_ -match '^Synth\d+Driver=spm$' }).Count -eq 1) 'JAWS 2026: 1 spm entry'
Check ($lines[$lines.IndexOf('Synth2Driver=spm') + 1] -eq 'Synth2UseEndpoint=x64|ARM64') 'JAWS 2026: UseEndpoint added after the Driver line'
$expected2027 = @('[Synthesizers]', 'Synth1Name=eloq', 'Synth1LongName=Eloquence Software', 'Synth1Driver=eloq',
    'Synth2Name=spm', 'Synth2LongName=Speaking Mouse', 'Synth2Driver=spm', 'Synth2UseEndpoint=x64|ARM64', '', '[Braille]', 'X=1')
Check (Same (Lines '2027') $expected2027) 'JAWS 2027: entry added as Synth2 before the blank line'

$loaded = Join-Path (Driver '2026') 'spm.jls'
$module = [Native.Kernel32]::LoadLibraryExW($loaded, [IntPtr]::Zero, 0x1100)
Check ($module -ne [IntPtr]::Zero) 'the driver is loaded the way JAWS loads it'
Check ((Run-Setup) -eq 0) 'an update while the driver is loaded exits with 0'
Check ((Get-ChildItem (Driver '2026') -Filter 'spm.jls.old-*').Count -eq 1) 'the loaded driver is moved aside'
Check ((Hash $loaded) -eq $driverHash) 'the new driver is in place'
Check (Same (Lines '2027') $expected2027) 'JAWS 2027: no duplicate lines'
Check ((Lines '2026' | Where-Object { $_ -match '^Synth2' }).Count -eq 4) 'JAWS 2026: no duplicate lines'
[Native.Kernel32]::FreeLibrary($module) | Out-Null
Check ((Run-Setup) -eq 0) 'a second update'
Check ((Get-ChildItem (Driver '2026') -Filter 'spm.jls.old-*').Count -eq 0) 'the moved-aside driver is deleted'

function Versions { (Get-Content (Join-Path $app 'install.ini') | Where-Object { $_ -match '^Versions=' }) -replace '^Versions=', '' }
Check ((Run-Setup $programs @('/JAWSVERSIONS=2027')) -eq 0) 'an update with only JAWS 2027 chosen'
Check (-not (Test-Path (Driver '2026'))) 'JAWS 2026: the driver is removed when the version is cleared'
Check (-not (Test-Path -LiteralPath (VoiceProfile '2026'))) 'JAWS 2026: the voice profile is removed'
Check (Same (Lines '2026') $after2026) 'JAWS 2026: the entry is removed'
Check ((Hash (Join-Path (Driver '2027') 'spm.jls')) -eq $driverHash) 'JAWS 2027 keeps the driver'
Check ((Versions) -eq '2027') 'install.ini records only JAWS 2027'
Check ((Run-Setup) -eq 0) 'an update without a choice'
Check (-not (Test-Path (Driver '2026')) -and (Versions) -eq '2027') 'keeps the earlier choice'
Check ((Run-Setup $programs @('/JAWSVERSIONS=2026,2027')) -eq 0) 'an update with both versions chosen'
Check ((Hash (Join-Path (Driver '2026') 'spm.jls')) -eq $driverHash -and (Test-Path -LiteralPath (VoiceProfile '2026'))) 'JAWS 2026 gets the driver and the profile again'
Check (Same (Lines '2026') ($after2026[0..9] + @('Synth3Name=spm', 'Synth3LongName=Speaking Mouse', 'Synth3Driver=spm', 'Synth3UseEndpoint=x64|ARM64') + $after2026[10..12])) 'JAWS 2026: the entry is added again as Synth3'
Check ((Versions) -eq '2026,2027') 'install.ini records both'
Check ((Run-Setup $programs @('/JAWSVERSIONS=2030')) -ne 0) 'a choice of no installed version is refused'
Check ((Versions) -eq '2026,2027' -and (Test-Path (Driver '2026'))) 'and changes nothing'

Run-Uninstall
foreach ($v in '2026', '2027') {
    Check (-not (Test-Path (Driver $v))) "JAWS ${v}: the driver folder is removed"
    Check (-not (Test-Path -LiteralPath (VoiceProfile $v))) "JAWS ${v}: the voice profile is removed"
}
Check (Same (Lines '2026') $after2026) 'JAWS 2026: entry removed, later entries renumbered, the rest unchanged'
Check (Same (Lines '2027') $before2027) 'JAWS 2027: JFW.INI is as before'
Check (-not (Test-Path $app)) 'the program folder is removed'

Remove-Item (Join-Path $programs '2026') -Recurse -Force
Check ((Run-Setup) -eq 0) 'setup with only JAWS 2027'
Check (Test-Path (Join-Path (Driver '2027') 'spm.jls')) 'JAWS 2027 gets the driver'
Check (-not (Test-Path (Join-Path $programs '2026'))) 'JAWS 2026 is left alone'
Check (Same (Lines '2026') $after2026) 'JAWS 2026: JFW.INI is untouched'
Run-Uninstall
Check (Same (Lines '2027') $before2027) 'JAWS 2027: JFW.INI is as before again'

$none = Join-Path $root 'no-jaws'
Check ((Run-Setup $none) -ne 0) 'without JAWS, setup refuses'
Check (-not (Test-Path $none) -and -not (Test-Path $app)) 'and installs nothing'

Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
if ($failures) { Write-Output "$failures checks failed"; exit 1 }
Write-Output 'installer: all checks passed'
