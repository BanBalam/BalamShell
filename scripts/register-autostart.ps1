#Requires -Version 5.1
<#
.SYNOPSIS
    Registers Balam Shell's instant-start Scheduled Task (zero delay, Priority = 4) and verifies
    that HKCU Winlogon\Shell stays on native explorer.exe.
.PARAMETER LauncherPath
    Optional path to balam-launcher.exe. Defaults to %LOCALAPPDATA%\Programs\BalamShell\balam-launcher.exe
    (or target\release\balam-launcher.exe when run inside the repository).
#>
[CmdletBinding()]
param(
    [string]$LauncherPath
)

$ErrorActionPreference = 'Stop'
$taskName = 'BalamShellAutostart'

# 1. Guarantee HKCU Winlogon\Shell stays on native Windows explorer.exe (never touches HKLM).
$winlogonKey = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
if (Test-Path $winlogonKey) {
    $shellVal = (Get-ItemProperty -Path $winlogonKey -Name 'Shell' -ErrorAction SilentlyContinue).Shell
    if ($shellVal -and ($shellVal.Trim('"').ToLowerInvariant() -notin @('explorer.exe', 'c:\windows\explorer.exe'))) {
        Remove-ItemProperty -Path $winlogonKey -Name 'Shell' -ErrorAction SilentlyContinue
        Write-Host "Restored HKCU Winlogon\Shell to native explorer.exe (was: $shellVal)." -ForegroundColor Yellow
    }
}

# 2. Remove legacy delayed HKCU\Run and Startup folder entries so Windows does not double-launch.
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
foreach ($val in @('BalamShell', 'Balam Shell')) {
    Remove-ItemProperty -Path $runKey -Name $val -ErrorAction SilentlyContinue
}
$startupDir = [Environment]::GetFolderPath('Startup')
if ($startupDir) {
    Get-ChildItem -Path $startupDir -Filter '*Balam*' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
}

# 3. Resolve balam-launcher.exe path.
if (-not $LauncherPath) {
    $installed = Join-Path $env:LOCALAPPDATA 'Programs\BalamShell\balam-launcher.exe'
    $localBuild = Join-Path $PSScriptRoot '..\target\release\balam-launcher.exe'
    if (Test-Path $installed) {
        $LauncherPath = $installed
    } elseif (Test-Path $localBuild) {
        $LauncherPath = (Resolve-Path $localBuild).Path
    } else {
        throw "balam-launcher.exe not found. Build with 'cargo build --release -p balam-launcher' or pass -LauncherPath."
    }
}
$LauncherPath = (Resolve-Path $LauncherPath).Path

# 4. Register AtLogOn Scheduled Task: Delay = 0, ExecutionTimeLimit = unlimited, Priority = 4 (Normal-High).
$userId = "$env:USERDOMAIN\$env:USERNAME"
$action = New-ScheduledTaskAction -Execute $LauncherPath -Argument '--daemon'
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $userId
$trigger.Delay = 'PT0S'
$principal = New-ScheduledTaskPrincipal -UserId $userId -LogonType Interactive -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -MultipleInstances IgnoreNew `
    -Priority 4 `
    -StartWhenAvailable

Register-ScheduledTask `
    -TaskName $taskName `
    -Action $action `
    -Trigger $trigger `
    -Principal $principal `
    -Settings $settings `
    -Description 'Instant logon launcher and watchdog for Balam Shell (zero delay, native Windows desktop intact).' `
    -Force | Out-Null

Write-Host "Registered '$taskName' -> `"$LauncherPath`" --daemon (AtLogOn, Delay=0, Priority=4, ExecutionTimeLimit=0)." -ForegroundColor Green
