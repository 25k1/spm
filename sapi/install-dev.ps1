param(
    [switch]$Uninstall,
    [string]$Source = '',
    [string]$Log = ''
)
. (Join-Path $PSScriptRoot 'common.ps1')
if (-not $Source) { $Source = Join-Path $PSScriptRoot '..\target\sapi' }
$folder = Join-Path $env:ProgramFiles 'Speaking Mouse SAPI 5 dev'

if (-not (Test-Administrator)) {
    Invoke-Elevated $PSCommandPath $(if ($Uninstall) { @('-Uninstall') } else { @('-Source', "`"$((Resolve-Path $Source).Path)`"") })
}
if ($Log) { Start-Transcript -Path $Log | Out-Null }

try {
    foreach ($build in $SapiBuilds) {
        $architecture = $build.Architecture
        $dll = Join-Path $folder "$architecture\spmsapi.dll"
        if ($Uninstall) {
            if (Test-Path $dll) {
                $code = Invoke-Registrar $build.Registrar @('/s', '/u', "`"$dll`"")
                if ($code -ne 0) { throw "regsvr32 /u failed for $dll with $code" }
                Write-Output "Unregistered $architecture"
            }
            continue
        }
        $built = Join-Path $Source "$architecture\spmsapi.dll"
        if (-not (Test-Path $built)) { throw "$built is not built" }
        New-Item -ItemType Directory -Force (Split-Path $dll) | Out-Null
        Get-ChildItem (Split-Path $dll) -Filter 'spmsapi.dll.old-*' -ErrorAction SilentlyContinue | ForEach-Object { Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue }
        if (Test-Path $dll) {
            Remove-Item $dll -Force -ErrorAction SilentlyContinue
            if (Test-Path $dll) { Rename-Item $dll "spmsapi.dll.old-$((Get-Date).Ticks)"; Write-Output "A program has the old $architecture DLL loaded; it was renamed aside" }
        }
        Copy-Item $built $dll
        $code = Invoke-Registrar $build.Registrar @('/s', "`"$dll`"")
        if ($code -ne 0) { throw "regsvr32 failed for $dll with $code" }
        Write-Output "Registered $architecture"
        Assert-Voices $build
    }
    if ($Uninstall -and (Test-Path $folder)) {
        Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue
        if (Test-Path $folder) { Write-Output "Cannot delete $folder while a program uses the voices; quit it and run this again" } else { Write-Output "Deleted $folder" }
    }
    if (-not $Uninstall) { Write-Output 'Restart the programs that should see the voices, then choose a Speaking Mouse voice' }
}
catch {
    Write-Output "Error: $_"
    exit 1
}
finally {
    if ($Log) { Stop-Transcript | Out-Null }
}
