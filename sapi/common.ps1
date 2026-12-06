$ErrorActionPreference = 'Stop'
$NativeArchitecture = if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'arm64' } else { 'x64' }
$SapiBuilds = @(
    @{ Architecture = $NativeArchitecture; Registrar = Join-Path $env:SystemRoot 'System32\regsvr32.exe'; Shell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe' },
    @{ Architecture = 'x86'; Registrar = Join-Path $env:SystemRoot 'SysWOW64\regsvr32.exe'; Shell = Join-Path $env:SystemRoot 'SysWOW64\WindowsPowerShell\v1.0\powershell.exe' }
)

function Test-Administrator {
    $principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
    $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Invoke-Elevated([string]$Script, [string[]]$Arguments) {
    $log = Join-Path $env:TEMP "spm-sapi-$PID.log"
    $all = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$Script`"", '-Log', "`"$log`"") + $Arguments
    $process = Start-Process powershell.exe -Verb RunAs -ArgumentList $all -Wait -PassThru
    if (Test-Path $log) {
        Get-Content $log | Where-Object { $_ -notmatch '^\*{10}|^(Start|End) time|^Windows PowerShell transcript|^(Username|RunAs User|Configuration Name|Machine|Host Application|Process ID|PSVersion|PSEdition|PSCompatibleVersions|BuildVersion|CLRVersion|WSManStackVersion|PSRemotingProtocolVersion|SerializationVersion|Transcript started)|^PS>TerminatingError' }
        Remove-Item $log
    }
    exit $process.ExitCode
}

function Invoke-Registrar([string]$Registrar, [string[]]$Arguments) {
    (Start-Process $Registrar -ArgumentList $Arguments -Wait -PassThru).ExitCode
}

$VoiceCheck = @'
$text = 'Raz, dva, tri, chetyre, pyat.'
$voice = New-Object -ComObject SAPI.SpVoice
$voices = $voice.GetVoices('Vendor=Speaking Mouse')
$sapiBytes = 0
if ($voices.Count -gt 0) {
    $voice.Voice = $voices.Item(0)
    $memory = New-Object -ComObject SAPI.SpMemoryStream
    $voice.AudioOutputStream = $memory
    [void]$voice.Speak($text)
    $sapiBytes = $memory.GetData().Length
}
Add-Type -AssemblyName System.Speech
$synthesizer = New-Object System.Speech.Synthesis.SpeechSynthesizer
$ours = @($synthesizer.GetInstalledVoices() | Where-Object { $_.VoiceInfo.Name -like 'Speaking Mouse *' })
$netBytes = 0
if ($ours.Count -gt 0) {
    $synthesizer.SelectVoice($ours[0].VoiceInfo.Name)
    $wave = New-Object IO.MemoryStream
    $synthesizer.SetOutputToWaveStream($wave)
    $synthesizer.Speak($text)
    $netBytes = $wave.Length
}
"$($voices.Count) $($ours.Count) $sapiBytes $netBytes"
'@

function Get-Voices([string]$Shell) {
    $sapi, $net, $sapiBytes, $netBytes = (& $Shell -NoProfile -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($VoiceCheck)))) -split ' '
    [pscustomobject]@{ Sapi = [int]$sapi; Net = [int]$net; SapiBytes = [int]$sapiBytes; NetBytes = [int]$netBytes }
}

function Assert-Voices([hashtable]$Build) {
    $found = Get-Voices $Build.Shell
    Write-Output "$($Build.Architecture): SAPI lists $($found.Sapi) voices and spoke $($found.SapiBytes) bytes, System.Speech lists $($found.Net) and spoke $($found.NetBytes)"
    if ($found.Sapi -notin 10, 11 -or $found.Net -ne $found.Sapi) { throw "the $($Build.Architecture) voices are not all listed" }
    if ($found.SapiBytes -lt 44100 -or $found.NetBytes -lt 44100) { throw "the $($Build.Architecture) voices did not speak" }
}
