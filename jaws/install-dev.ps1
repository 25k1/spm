param(
    [switch]$Uninstall,
    [string[]]$Version = @(),
    [string]$Jls = '',
    [string]$Log = ''
)
$ErrorActionPreference = 'Stop'
$supported = @('2026', '2027')
$architecture = if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'arm64' } else { 'x64' }
if (-not $Jls) { $Jls = Join-Path $PSScriptRoot "..\target\jaws\$architecture\spm.jls" }
if (-not $Version) {
    $Version = @($supported | Where-Object { Test-Path (Join-Path $env:ProgramFiles "Freedom Scientific\JAWS\$_") })
    if (-not $Version) { Write-Output "No JAWS $($supported -join ' or ') is installed"; exit 1 }
}

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $Log = Join-Path $env:TEMP "spm-jaws-install-$PID.log"
    $arguments = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Version', ($Version -join ','), '-Log', "`"$Log`"")
    if ($Uninstall) { $arguments += '-Uninstall' } else { $arguments += @('-Jls', "`"$((Resolve-Path $Jls).Path)`"") }
    $process = Start-Process powershell.exe -Verb RunAs -ArgumentList $arguments -Wait -PassThru
    if (Test-Path $Log) { Get-Content $Log | Where-Object { $_ -notmatch '^\*{10}|^(Start|End) time|^Windows PowerShell transcript|^(Username|RunAs User|Configuration Name|Machine|Host Application|Process ID|PSVersion|PSEdition|PSCompatibleVersions|BuildVersion|CLRVersion|WSManStackVersion|PSRemotingProtocolVersion|SerializationVersion|Transcript started)' }; Remove-Item $Log }
    exit $process.ExitCode
}
if ($Log) { Start-Transcript -Path $Log | Out-Null }

try {
    $Version = @($Version | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
    foreach ($v in $Version) {
        if ($supported -notcontains $v) { throw "JAWS $v is not supported; supported are $($supported -join ' and ')" }
        $ansi = [Text.Encoding]::Default
        $jaws = Join-Path $env:ProgramFiles "Freedom Scientific\JAWS\$v"
        $settings = Join-Path $env:ProgramData "Freedom Scientific\JAWS\$v\SETTINGS"
        $ini = Join-Path $settings 'Init\JFW.INI'
        $driverFolder = Join-Path $jaws 'Speech\Drivers\spm'
        $profileName = 'Speaking Mouse.vpf'
        $voiceProfile = Join-Path $settings "VoiceProfiles\$profileName"
        if (-not (Test-Path $jaws) -or -not (Test-Path $ini)) { throw "JAWS $v is not installed" }
        Write-Output "JAWS ${v}:"

        $lines = [Collections.Generic.List[string]]::new([IO.File]::ReadAllLines($ini, $ansi))
        $start = -1
        for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i].Trim() -ieq '[Synthesizers]') { $start = $i; break } }
        if ($start -lt 0) { throw "JFW.INI has no [Synthesizers] section" }
        $end = $lines.Count
        for ($i = $start + 1; $i -lt $lines.Count; $i++) { if ($lines[$i].TrimStart().StartsWith('[')) { $end = $i; break } }
        $ours = $null
        $last = 0
        for ($i = $start + 1; $i -lt $end; $i++) {
            if ($lines[$i] -match '^Synth(\d+)Name=') { $last = [Math]::Max($last, [int]$Matches[1]) }
            if ($lines[$i] -match '^Synth(\d+)Driver=spm\s*$') { $ours = [int]$Matches[1] }
        }
        $backup = { Copy-Item $ini "$ini.bak-spm-$(Get-Date -Format yyyyMMdd-HHmmss)" }

        if ($Uninstall) {
            if ($ours) {
                & $backup
                $kept = [Collections.Generic.List[string]]::new()
                for ($i = 0; $i -lt $lines.Count; $i++) {
                    $line = $lines[$i]
                    if ($i -gt $start -and $i -lt $end -and $line -match '^Synth(\d+)([A-Za-z]+=.*)$') {
                        $n = [int]$Matches[1]
                        if ($n -eq $ours) { continue }
                        if ($n -gt $ours) { $line = "Synth$($n - 1)$($Matches[2])" }
                    }
                    $kept.Add($line)
                }
                [IO.File]::WriteAllLines($ini, $kept, $ansi)
                Write-Output "Removed Synth$ours (spm) from JFW.INI"
            }
            if (Test-Path $driverFolder) {
                try { Remove-Item $driverFolder -Recurse -Force; Write-Output "Deleted $driverFolder" }
                catch { Write-Output "Cannot delete $driverFolder while JAWS uses it; quit JAWS and run this again" }
            }
            if (Test-Path -LiteralPath $voiceProfile) { Remove-Item -LiteralPath $voiceProfile -Force; Write-Output "Deleted $voiceProfile" }
            continue
        }

        if (-not (Test-Path $Jls)) { throw "The $architecture driver is not built: $Jls" }
        New-Item -ItemType Directory -Force $driverFolder | Out-Null
        $target = Join-Path $driverFolder 'spm.jls'
        Get-ChildItem $driverFolder -Filter 'spm.jls.old-*' -ErrorAction SilentlyContinue | ForEach-Object { try { Remove-Item $_.FullName -Force } catch { } }
        if (Test-Path $target) {
            try { Remove-Item $target -Force }
            catch { Rename-Item $target "spm.jls.old-$((Get-Date).Ticks)"; Write-Output 'JAWS has the old driver loaded; it was renamed aside' }
        }
        Copy-Item $Jls $target
        Write-Output "Installed $target"
        $text = [IO.File]::ReadAllText((Join-Path $PSScriptRoot $profileName), [Text.Encoding]::UTF8)
        [IO.File]::WriteAllText($voiceProfile, $text, $ansi)
        Write-Output "Installed $voiceProfile"
        if ($ours) {
            if (-not ($lines | Where-Object { $_ -match "^Synth${ours}UseEndpoint=" })) {
                & $backup
                $driverLine = $lines.FindIndex([Predicate[string]] { param($l) $l -match "^Synth${ours}Driver=" })
                $lines.Insert($driverLine + 1, "Synth${ours}UseEndpoint=x64|ARM64")
                [IO.File]::WriteAllLines($ini, $lines, $ansi)
                Write-Output "Let JAWS choose the audio device of Synth$ours"
            }
            Write-Output "JFW.INI already lists the driver as Synth$ours"
        } else {
            & $backup
            $n = $last + 1
            $at = $end
            while ($at - 1 -gt $start -and [string]::IsNullOrWhiteSpace($lines[$at - 1])) { $at-- }
            $lines.InsertRange($at, [string[]]@("Synth${n}Name=spm", "Synth${n}LongName=Speaking Mouse", "Synth${n}Driver=spm", "Synth${n}UseEndpoint=x64|ARM64"))
            [IO.File]::WriteAllLines($ini, $lines, $ansi)
            Write-Output "Added Synth$n (spm) to JFW.INI"
        }
    }
    if (-not $Uninstall) { Write-Output 'Restart JAWS, then choose the Speaking Mouse voice profile' }
}
catch {
    Write-Output "Error: $_"
    exit 1
}
finally {
    if ($Log) { Stop-Transcript | Out-Null }
}
