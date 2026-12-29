#Requires -Version 5.1
<#
.SYNOPSIS
    Cleanly installs or updates Balam Shell (multi-binary bundle) from the latest GitHub Release.
.DESCRIPTION
    Prefers balam-shell-bundle-x64.zip (containing balam-shell.exe, balam-launcher.exe,
    BalamRescue.cmd, and SHA256SUMS.txt) from BanBalam/BalamShell, falling back to balam-shell.exe
    for legacy releases. Verifies SHA-256 digests, stops any running instance cleanly, replaces
    installed binaries in %LOCALAPPDATA%\Programs\BalamShell\ while preserving config.toml, cleans
    temporary files, and launches the updated shell.
#>
$ErrorActionPreference = 'Stop'

$repo = 'BanBalam/BalamShell'
$api = "https://api.github.com/repos/$repo/releases/latest"
$tmp = Join-Path $env:TEMP ("balam-shell-update-" + [guid]::NewGuid().ToString('N'))
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\BalamShell'

try {
    Write-Host "Checking latest Balam Shell release..." -ForegroundColor Cyan
    $headers = @{ 'User-Agent' = 'BalamShell-Installer' }
    $rel = Invoke-RestMethod -Uri $api -Headers $headers -TimeoutSec 30
    $bundleAsset = $rel.assets | Where-Object { $_.name -eq 'balam-shell-bundle-x64.zip' } | Select-Object -First 1
    $exeAsset = $rel.assets | Where-Object { $_.name -eq 'balam-shell.exe' } | Select-Object -First 1
    $sumAsset = $rel.assets | Where-Object { $_.name -eq 'SHA256SUMS.txt' } | Select-Object -First 1

    $targetAsset = if ($bundleAsset) { $bundleAsset } else { $exeAsset }
    if (-not $targetAsset) {
        throw "No Balam Shell asset found in release $($rel.tag_name)."
    }

    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    $dlPath = Join-Path $tmp $targetAsset.name

    Write-Host "Downloading $($targetAsset.name) ($($rel.tag_name))..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $targetAsset.browser_download_url -OutFile $dlPath -Headers $headers -UseBasicParsing -TimeoutSec 120

    $actual = (Get-FileHash -Path $dlPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $expected = $null
    if ($targetAsset.digest -and $targetAsset.digest -match '^sha256:([0-9a-fA-F]{64})$') {
        $expected = $Matches[1].ToLowerInvariant()
    } elseif ($sumAsset) {
        $sumText = (Invoke-WebRequest -Uri $sumAsset.browser_download_url -Headers $headers -UseBasicParsing -TimeoutSec 30).Content
        $escapedName = [regex]::Escape($targetAsset.name)
        if ($sumText -match "([0-9a-fA-F]{64})\s+\*?$escapedName") {
            $expected = $Matches[1].ToLowerInvariant()
        }
    }

    if (-not $expected) {
        throw "Could not verify SHA-256 digest for $($targetAsset.name); aborting."
    }
    if ($actual -ne $expected) {
        throw "SHA-256 mismatch! Expected $expected, got $actual."
    }
    Write-Host "SHA-256 verified ($actual)." -ForegroundColor Green

    if ($bundleAsset) {
        $extractDir = Join-Path $tmp 'bundle'
        Expand-Archive -Path $dlPath -DestinationPath $extractDir -Force

        # Verify inner SHA256SUMS.txt for every bundled binary before copying.
        $innerSums = Join-Path $extractDir 'SHA256SUMS.txt'
        if (-not (Test-Path $innerSums)) {
            throw "Bundle is missing inner SHA256SUMS.txt."
        }
        foreach ($line in Get-Content $innerSums) {
            if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?([^\s/\\]+)\s*$') {
                $expHash = $Matches[1].ToLowerInvariant()
                $fname = $Matches[2]
                $fpath = Join-Path $extractDir $fname
                if (-not (Test-Path $fpath)) { throw "Missing bundled file: $fname" }
                $gotHash = (Get-FileHash -Path $fpath -Algorithm SHA256).Hash.ToLowerInvariant()
                if ($gotHash -ne $expHash) { throw "Inner SHA-256 mismatch for $fname" }
            }
        }

        # Guarantee HKCU Winlogon\Shell remains on native explorer.exe (zero grey screen).
        $winlogonKey = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
        if (Test-Path $winlogonKey) {
            $shellVal = (Get-ItemProperty -Path $winlogonKey -Name 'Shell' -ErrorAction SilentlyContinue).Shell
            if ($shellVal -and ($shellVal.Trim('"').ToLowerInvariant() -notin @('explorer.exe', 'c:\windows\explorer.exe'))) {
                Remove-ItemProperty -Path $winlogonKey -Name 'Shell' -ErrorAction SilentlyContinue
            }
        }

        $installedLauncher = Join-Path $installDir 'balam-launcher.exe'
        if (Test-Path $installedLauncher) {
            Start-Process -FilePath $installedLauncher -ArgumentList '--restore' -Wait -NoNewWindow -ErrorAction SilentlyContinue
        }
        $installedShell = Join-Path $installDir 'balam-shell.exe'
        if (Test-Path $installedShell) {
            Start-Process -FilePath $installedShell -ArgumentList '--quit' -Wait -NoNewWindow -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 600
        }

        New-Item -ItemType Directory -Force -Path $installDir | Out-Null
        foreach ($bin in @('balam-shell.exe', 'balam-launcher.exe', 'BalamRescue.cmd')) {
            $src = Join-Path $extractDir $bin
            if (Test-Path $src) {
                Copy-Item -Path $src -Destination (Join-Path $installDir $bin) -Force
            }
        }
        # Clean up legacy balam-files.exe binary and HKCU folder/drive shell associations if present.
        $legacyFiles = Join-Path $installDir 'balam-files.exe'
        if (Test-Path $legacyFiles) {
            Remove-Item -Path $legacyFiles -Force -ErrorAction SilentlyContinue
        }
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
        if (Test-Path $installedLauncher) {
            Start-Process -FilePath $installedLauncher -ArgumentList '--register-task' -Wait -NoNewWindow -ErrorAction SilentlyContinue
            Write-Host "Installed multi-binary bundle cleanly (zero-delay Scheduled Task registered, settings preserved)." -ForegroundColor Cyan
            Start-Process -FilePath $installedLauncher -ArgumentList '--daemon'
        } else {
            Write-Host "Installed multi-binary bundle cleanly (settings preserved)." -ForegroundColor Cyan
            Start-Process -FilePath (Join-Path $installDir 'balam-shell.exe')
        }
    } else {
        Write-Host "Installing cleanly (replacing previous executable, keeping settings)..." -ForegroundColor Cyan
        $proc = Start-Process -FilePath $dlPath -ArgumentList '--install' -PassThru
        if (-not $proc.WaitForExit(30000)) {
            throw "Installer timed out after 30 seconds."
        }
        if ($proc.ExitCode -ne 0) {
            throw "Installer exited with code $($proc.ExitCode)."
        }
    }

    Write-Host "Balam Shell $($rel.tag_name) is installed and running." -ForegroundColor Green
} finally {
    if (Test-Path $tmp) {
        Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}
