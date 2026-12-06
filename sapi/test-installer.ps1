param(
    [string]$Setup,
    [string]$Stage,
    [string]$Log = ''
)
. (Join-Path $PSScriptRoot 'common.ps1')
if (-not (Test-Administrator)) {
    Invoke-Elevated $PSCommandPath @('-Setup', "`"$((Resolve-Path $Setup).Path)`"", '-Stage', "`"$((Resolve-Path $Stage).Path)`"")
}
if ($Log) { Start-Transcript -Path $Log | Out-Null }

$app = Join-Path $env:ProgramFiles 'Speaking Mouse for SAPI 5'
$dev = Join-Path $env:ProgramFiles 'Speaking Mouse SAPI 5 dev'
$classes = @('{3FEE4A13-3D34-40D4-96A5-400642E643F2}', '{10C57FED-CE82-4ACF-9EC7-1055A99B6F53}')
$views = @('Registry64', 'Registry32')
$script:failures = 0

function Check([bool]$Ok, [string]$What) {
    if ($Ok) { Write-Output "ok   $What" } else { Write-Output "FAIL $What"; $script:failures++ }
}

function Open-Key([string]$View, [string]$Path) {
    [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', $View).OpenSubKey($Path)
}

function Server([string]$View, [string]$Class) {
    $key = Open-Key $View "SOFTWARE\Classes\CLSID\$Class\InprocServer32"
    if ($key) { $key.GetValue('') } else { $null }
}

function Enumerated([string]$View) {
    $null -ne (Open-Key $View 'SOFTWARE\Microsoft\Speech\Voices\TokenEnums\SpeakingMouse')
}

function Run-Setup {
    (Start-Process $Setup -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') -Wait -PassThru).ExitCode
}

function Check-Installed([string]$When) {
    for ($i = 0; $i -lt $SapiBuilds.Count; $i++) {
        $build = $SapiBuilds[$i]
        $dll = Join-Path $app "$($build.Architecture)\spmsapi.dll"
        Check (Test-Path $dll) "$When`: $($build.Architecture) DLL installed"
        foreach ($class in $classes) { Check ((Server $views[$i] $class) -eq $dll) "$When`: $($build.Architecture) class $class registered to the installed DLL" }
        Check (Enumerated $views[$i]) "$When`: $($build.Architecture) token enumerator registered"
        try { Assert-Voices $build; Check $true "$When`: $($build.Architecture) voices listed and speaking" }
        catch { Check $false "$When`: $($build.Architecture) voices: $_" }
    }
}

$devWasRegistered = "$(Server 'Registry64' $classes[0])".StartsWith($dev, [StringComparison]::OrdinalIgnoreCase)
$holder = $null
try {
    Check ((Run-Setup) -eq 0) 'install: setup succeeded'
    Check-Installed 'install'
    Check (Test-Path (Join-Path $app 'USER_GUIDE.md')) 'install: user guide installed'
    $staged = @(Get-ChildItem (Join-Path $Stage 'licenses') -Directory).Count
    $installed = @(Get-ChildItem (Join-Path $app 'licenses') -Directory -ErrorAction SilentlyContinue).Count
    Check ($staged -gt 0 -and $installed -eq $staged) "install: licenses of $installed crates installed"

    $ready = Join-Path $env:TEMP "spm-sapi-holder-$PID"
    $hold = "`$v = New-Object -ComObject SAPI.SpVoice; `$v.Voice = `$v.GetVoices('Vendor=Speaking Mouse').Item(0); `$v.AudioOutputStream = New-Object -ComObject SAPI.SpMemoryStream; [void]`$v.Speak('raz'); Set-Content '$ready' 'ready'; Start-Sleep 120"
    $holder = Start-Process $SapiBuilds[0].Shell -ArgumentList @('-NoProfile', '-EncodedCommand', [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($hold))) -WindowStyle Hidden -PassThru
    $waited = 0
    while (-not (Test-Path $ready) -and $waited -lt 60) { Start-Sleep 1; $waited++ }
    Check (Test-Path $ready) 'update: a program has the voices loaded'
    $native = Join-Path $app $SapiBuilds[0].Architecture
    Check ((Run-Setup) -eq 0) 'update while loaded: setup succeeded'
    Check (@(Get-ChildItem $native -Filter 'spmsapi.dll.old-*').Count -eq 1) 'update while loaded: the loaded DLL was moved aside'
    Check-Installed 'update while loaded'
    Stop-Process -Id $holder.Id -Force
    $holder.WaitForExit()
    $holder = $null
    Remove-Item $ready -ErrorAction SilentlyContinue
    Check ((Run-Setup) -eq 0) 'update: setup succeeded'
    Check (@(Get-ChildItem $native -Filter 'spmsapi.dll.old-*').Count -eq 0) 'update: the moved DLL was deleted'

    $uninstaller = Join-Path $app 'unins000.exe'
    Start-Process $uninstaller -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') -Wait
    $waited = 0
    while ((Test-Path $app) -and $waited -lt 60) { Start-Sleep 1; $waited++ }
    Check (-not (Test-Path $app)) 'uninstall: the folder is gone'
    for ($i = 0; $i -lt $SapiBuilds.Count; $i++) {
        $build = $SapiBuilds[$i]
        foreach ($class in $classes) { Check ($null -eq (Server $views[$i] $class)) "uninstall: $($build.Architecture) class $class removed" }
        Check (-not (Enumerated $views[$i])) "uninstall: $($build.Architecture) token enumerator removed"
        $left = Get-Voices $build.Shell
        Check ($left.Sapi -eq 0 -and $left.Net -eq 0) "uninstall: $($build.Architecture) lists no Speaking Mouse voice"
    }
}
catch {
    Check $false "error: $_"
}
finally {
    if ($holder) { Stop-Process -Id $holder.Id -Force -ErrorAction SilentlyContinue }
    if ($devWasRegistered) {
        foreach ($build in $SapiBuilds) {
            $dll = Join-Path $dev "$($build.Architecture)\spmsapi.dll"
            if (Test-Path $dll) { [void](Invoke-Registrar $build.Registrar @('/s', "`"$dll`"")) }
        }
        Write-Output 'The development install is registered again'
    }
    if ($script:failures -eq 0) { Write-Output 'installer: all checks passed' } else { Write-Output "installer: $script:failures checks failed" }
    if ($Log) { Stop-Transcript | Out-Null }
}
exit [int]($script:failures -gt 0)
