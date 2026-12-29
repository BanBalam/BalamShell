<#
.SYNOPSIS
    Read-only RAM benchmark for Windows 11 UI hosts vs. the Balam Shell ecosystem.
.DESCRIPTION
    Measures total system memory, active Windows UI host processes, and Balam Shell
    ecosystem binaries (Working Set and Private Bytes), printing a reproducible
    Markdown table. Performs zero writes and touches no user data.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'

function Get-ProcessMetrics {
    param([string[]]$Names)

    $rows = @()
    foreach ($name in $Names) {
        $procs = @(Get-Process -Name $name -ErrorAction SilentlyContinue)
        $count = $procs.Count
        $wsBytes = 0L
        $privBytes = 0L
        foreach ($p in $procs) {
            $wsBytes += [int64]$p.WorkingSet64
            $privBytes += [int64]$p.PrivateMemorySize64
        }
        $rows += [PSCustomObject]@{
            Name      = $name
            Instances = $count
            WorkingMB = [math]::Round($wsBytes / 1MB, 1)
            PrivateMB = [math]::Round($privBytes / 1MB, 1)
            WsBytes   = $wsBytes
            PrivBytes = $privBytes
        }
    }
    return $rows
}

$os = Get-CimInstance Win32_OperatingSystem
$totalGB = [math]::Round(($os.TotalVisibleMemorySize * 1KB) / 1GB, 2)
$freeGB = [math]::Round(($os.FreePhysicalMemory * 1KB) / 1GB, 2)
$usedGB = [math]::Round($totalGB - $freeGB, 2)
$usedPct = if ($totalGB -gt 0) { [math]::Round(($usedGB / $totalGB) * 100, 1) } else { 0.0 }
$winBuild = "$($os.Caption) (Build $($os.BuildNumber))"
$stamp = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss zzz')

$winHosts = @(
    'explorer',
    'SearchHost',
    'msedgewebview2',
    'StartMenuExperienceHost',
    'ShellExperienceHost',
    'TextInputHost',
    'CrossDeviceResume'
)

$balamProcs = @(
    'balam-launcher',
    'balam-shell',
    'balam-files'
)

$winRows = Get-ProcessMetrics -Names $winHosts
$balamRows = Get-ProcessMetrics -Names $balamProcs

$winWsSum = 0L
$winPrivSum = 0L
$winInstSum = 0
foreach ($r in $winRows) {
    $winWsSum += $r.WsBytes
    $winPrivSum += $r.PrivBytes
    $winInstSum += $r.Instances
}

$balamWsSum = 0L
$balamPrivSum = 0L
$balamInstSum = 0
foreach ($r in $balamRows) {
    $balamWsSum += $r.WsBytes
    $balamPrivSum += $r.PrivBytes
    $balamInstSum += $r.Instances
}

Write-Output "## Balam Shell RAM Benchmark"
Write-Output ""
Write-Output "- **OS:** $winBuild"
Write-Output "- **Measured:** $stamp"
Write-Output "- **System RAM:** $usedGB GB / $totalGB GB used ($usedPct% | $freeGB GB free)"
Write-Output ""
Write-Output "| Group | Process | Instances | Working Set (MB) | Private (MB) |"
Write-Output "|---|---|---:|---:|---:|"

foreach ($r in $winRows) {
    Write-Output ("| Windows UI | ``{0}`` | {1} | {2:N1} | {3:N1} |" -f $r.Name, $r.Instances, $r.WorkingMB, $r.PrivateMB)
}
Write-Output ("| **Windows UI Subtotal** | **7 monitored hosts** | **{0}** | **{1:N1}** | **{2:N1}** |" -f $winInstSum, [math]::Round($winWsSum / 1MB, 1), [math]::Round($winPrivSum / 1MB, 1))

foreach ($r in $balamRows) {
    Write-Output ("| Balam Shell | ``{0}`` | {1} | {2:N1} | {3:N1} |" -f $r.Name, $r.Instances, $r.WorkingMB, $r.PrivateMB)
}
Write-Output ("| **Balam Subtotal** | **3 ecosystem binaries** | **{0}** | **{1:N1}** | **{2:N1}** |" -f $balamInstSum, [math]::Round($balamWsSum / 1MB, 1), [math]::Round($balamPrivSum / 1MB, 1))
