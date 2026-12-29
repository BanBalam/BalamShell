#Requires -Version 5.1
<#
.SYNOPSIS
    Emergency rollback for Balam Shell: stops Balam Shell & balam-launcher, restores native
    Shell_TrayWnd / Shell_SecondaryTrayWnd, verifies Winlogon\Shell is explorer.exe, and removes
    the BalamShellAutostart Scheduled Task.
.PARAMETER KeepTask
    Keep the BalamShellAutostart Scheduled Task registered (only stop and restore current session).
#>
[CmdletBinding()]
param(
    [switch]$KeepTask
)

$ErrorActionPreference = 'Continue'
$taskName = 'BalamShellAutostart'

Write-Host 'Restoring native Windows taskbar and defaults...' -ForegroundColor Cyan

# 1. Invoke native --restore-default on balam-launcher / balam-shell if installed.
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\BalamShell'
$launcher = Join-Path $installDir 'balam-launcher.exe'
$shell = Join-Path $installDir 'balam-shell.exe'
$flag = if ($KeepTask) { '--restore' } else { '--restore-default' }

if (Test-Path $launcher) {
    Start-Process -FilePath $launcher -ArgumentList $flag -Wait -NoNewWindow -ErrorAction SilentlyContinue
} elseif (Test-Path $shell) {
    Start-Process -FilePath $shell -ArgumentList $flag -Wait -NoNewWindow -ErrorAction SilentlyContinue
}

# 2. Ensure watchdog and shell processes are stopped cleanly.
foreach ($proc in @('balam-launcher', 'balam-shell')) {
    Get-Process -Name $proc -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}

# 3. Guarantee HKCU Winlogon\Shell stays on native Windows explorer.exe (never touches HKLM).
$winlogonKey = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
if (Test-Path $winlogonKey) {
    $shellVal = (Get-ItemProperty -Path $winlogonKey -Name 'Shell' -ErrorAction SilentlyContinue).Shell
    if ($shellVal -and ($shellVal.Trim('"').ToLowerInvariant() -notin @('explorer.exe', 'c:\windows\explorer.exe'))) {
        Remove-ItemProperty -Path $winlogonKey -Name 'Shell' -ErrorAction SilentlyContinue
        Write-Host "Cleared HKCU Winlogon\Shell override (was: $shellVal)." -ForegroundColor Yellow
    }
}

# 4. Restore default File Explorer associations, MinAnimate, and temporary state files.
foreach ($clsKey in @(
    'HKCU:\Software\Classes\Directory\shell\open\command',
    'HKCU:\Software\Classes\Drive\shell\open\command'
)) {
    if (Test-Path $clsKey) {
        $v = (Get-ItemProperty -Path $clsKey -Name '(default)' -ErrorAction SilentlyContinue).'(default)'
        if ($v -and $v.ToLowerInvariant().Contains('balam-files.exe')) {
            Remove-Item -Path $clsKey -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
Set-ItemProperty -Path 'HKCU:\Control Panel\Desktop\WindowMetrics' -Name 'MinAnimate' -Value '1' -ErrorAction SilentlyContinue

$dataDir = Join-Path $env:LOCALAPPDATA 'BalamShell'
foreach ($f in @('taskbar.txt', 'anim.txt')) {
    Remove-Item -Path (Join-Path $dataDir $f) -Force -ErrorAction SilentlyContinue
}

# 5. Explicitly show Shell_TrayWnd and Shell_SecondaryTrayWnd + restore ABS_ALWAYSONTOP via Win32.
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class BalamNativeRestore {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    public struct APPBARDATA {
        public int cbSize;
        public IntPtr hWnd;
        public uint uCallbackMessage;
        public uint uEdge;
        public RECT rc;
        public IntPtr lParam;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);

    [DllImport("user32.dll")]
    public static extern bool ShowWindowAsync(IntPtr hWnd, int cmd);

    [DllImport("shell32.dll")]
    public static extern UIntPtr SHAppBarMessage(uint msg, ref APPBARDATA data);

    public static void ShowTaskbars() {
        const int SW_SHOWNA = 8;
        const uint ABM_SETSTATE = 0x0000000A;
        const int ABS_ALWAYSONTOP = 0x00000002;
        IntPtr first = IntPtr.Zero;
        foreach (var cls in new[] { "Shell_TrayWnd", "Shell_SecondaryTrayWnd" }) {
            IntPtr after = IntPtr.Zero;
            while (true) {
                IntPtr h = FindWindowExW(IntPtr.Zero, after, cls, null);
                if (h == IntPtr.Zero) break;
                if (first == IntPtr.Zero) first = h;
                ShowWindowAsync(h, SW_SHOWNA);
                after = h;
            }
        }
        if (first != IntPtr.Zero) {
            var d = new APPBARDATA { cbSize = Marshal.SizeOf<APPBARDATA>(), hWnd = first, lParam = (IntPtr)ABS_ALWAYSONTOP };
            SHAppBarMessage(ABM_SETSTATE, ref d);
            ShowWindowAsync(first, SW_SHOWNA);
        }
    }
}
"@ -ErrorAction SilentlyContinue

try { [BalamNativeRestore]::ShowTaskbars() } catch {}

# 6. Remove Scheduled Task and legacy HKCU\Run entries unless -KeepTask was requested.
if (-not $KeepTask) {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    foreach ($val in @('BalamShell', 'Balam Shell')) {
        Remove-ItemProperty -Path $runKey -Name $val -ErrorAction SilentlyContinue
    }
    Write-Host "Removed scheduled task '$taskName'." -ForegroundColor Green
}

# 7. Ensure explorer.exe is running (never kills it).
if (-not (Get-Process -Name 'explorer' -ErrorAction SilentlyContinue)) {
    Start-Process (Join-Path $env:SystemRoot 'explorer.exe')
}

Write-Host 'Native Windows desktop and taskbar restored cleanly.' -ForegroundColor Green
