# The honest test of the Windows installer: install it silently into a folder of
# its own, run it again over that copy as an update, then uninstall it, and check
# what each step left behind (docs/research/updater-installer-2026-12/
# retinue-installer.md §6.1). The release workflow runs it with -Start on the
# installer it just built; on your own PC it is opt-in (`npm run installer:smoke`),
# because it runs a real installer.
#
# It installs into a folder of its own and gives back the two registry keys and
# the Run value it has to borrow. It cannot prove a real in-app update (the
# updater's quiet install, the relaunch and the update marker) or how the pages
# look; those need a release and an eye (docs/operations/updater.md).
[CmdletBinding()]
param(
    # The built installer. Default: the newest NSIS setup under target/release/bundle/nsis.
    [string]$Installer = '',
    # Also open the installed app in an empty data folder and wait for its daemon.
    [switch]$Start,
    # Keep the temporary install folder (and its uninstaller) for inspection.
    [switch]$Keep
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3.0

$repoRoot = Split-Path -Parent $PSScriptRoot
$productName = 'Retinue'

function Write-Step([string]$Message) {
    Write-Host "== $Message"
}

function Assert-True {
    param([bool]$Ok, [string]$Message)
    if (-not $Ok) { throw $Message }
}

if (-not $Installer) {
    $bundleDir = Join-Path $repoRoot 'target\release\bundle\nsis'
    if (-not (Test-Path $bundleDir)) {
        $bundleDir = Join-Path $repoRoot 'target\desktop-release\release\bundle\nsis'
    }
    $candidate = Get-ChildItem $bundleDir -Filter '*-setup.exe' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $candidate) {
        throw 'No NSIS installer found. Build one with npm run desktop:bundle, or pass -Installer <path>.'
    }
    $Installer = $candidate.FullName
}
$Installer = [System.IO.Path]::GetFullPath($Installer)
Assert-True (Test-Path $Installer) "The installer does not exist: $Installer"
Assert-True ($Installer -like '*-setup.exe') "That is not an NSIS setup file: $Installer"
Write-Step "Installer: $Installer"

# A running Retinue is force-closed by the installer's Restart Manager check, and
# that check finds the *real* copy. Refuse rather than interrupt the owner.
if (Get-Process -Name $productName -ErrorAction SilentlyContinue) {
    throw "Retinue is running. Quit it before running the installer smoke test."
}

# A path with spaces is fine: NSIS takes everything after /D unquoted, which is
# why the whole argument string is built by hand below.
$installDir = Join-Path $env:TEMP ("retinue-installer-smoke-{0}" -f ([guid]::NewGuid().ToString('N').Substring(0, 8)))
$registryBackup = Join-Path $env:TEMP ("retinue-installer-smoke-{0}.reg" -f ([guid]::NewGuid().ToString('N').Substring(0, 8)))
New-Item -ItemType Directory -Force -Path $installDir | Out-Null

# The keys the NSIS template writes: the Add or remove programs entry and the
# install location it restores from. An uninstall also removes the "Retinue"
# value from HKCU's Run key, which is the owner's own start-with-Windows switch,
# so that one value is snapshot and restored too.
$config = Get-Content (Join-Path $repoRoot 'apps\desktop\src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
$publisher = $config.bundle.publisher
$keys = @(
    "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\$productName",
    "HKCU\Software\$publisher\$productName"
)
$runKey = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run'
$desktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) "$productName.lnk"
$desktopLinkTime = if (Test-Path $desktopLink) { (Get-Item $desktopLink).LastWriteTimeUtc } else { $null }

# Snapshot the keys with their exact value types. Restoration is
# delete-then-import, in the finally block, whatever the assertions did.
$savedKeys = @{}
$index = 0
foreach ($key in $keys) {
    $file = "$registryBackup.$index"
    $index += 1
    if (Test-Path "Registry::$key") {
        & reg.exe export "$key" "$file" /y | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Could not export $key" }
        $savedKeys[$key] = $file
    } else {
        $savedKeys[$key] = $null
    }
}
$savedRunEntry = Get-ItemProperty $runKey -Name $productName -ErrorAction SilentlyContinue
$savedRun = if ($null -eq $savedRunEntry) { $null } else { $savedRunEntry.$productName }

function Invoke-Installer([string]$Path, [string[]]$Arguments) {
    $start = [System.Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $Path
    # No quoting anywhere: NSIS reads /D as "the rest of the command line".
    $start.Arguments = $Arguments -join ' '
    $start.UseShellExecute = $false
    $process = [System.Diagnostics.Process]::Start($start)
    if (-not $process.WaitForExit(600000)) {
        throw "The installer did not finish within ten minutes: $Path"
    }
    return $process.ExitCode
}

function Get-InstallLocation {
    $key = "Registry::HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\$productName"
    if (-not (Test-Path $key)) { return $null }
    $entry = Get-ItemProperty $key -Name InstallLocation -ErrorAction SilentlyContinue
    if ($null -eq $entry) { return $null }
    return $entry.InstallLocation
}

try {
    Write-Step "Installing silently into $installDir"
    $code = Invoke-Installer $Installer @('/S', '/NS', "/D=$installDir")
    Assert-True ($code -eq 0) "The silent install exited with $code."
    foreach ($file in @("$productName.exe", 'retinued.exe', 'retinue-hook.exe', 'uninstall.exe')) {
        Assert-True (Test-Path (Join-Path $installDir $file)) "The install is missing $file."
    }
    Assert-True ((Get-InstallLocation) -eq "`"$installDir`"") "The uninstall entry does not point at the temporary copy: $(Get-InstallLocation)"
    Write-Host '   installed: the app, the daemon, the hook and the uninstaller are there'

    Write-Step 'Updating the same copy with /UPDATE'
    $code = Invoke-Installer $Installer @('/S', '/UPDATE', '/NS', "/D=$installDir")
    Assert-True ($code -eq 0) "The update exited with $code."
    foreach ($file in @("$productName.exe", 'retinued.exe', 'retinue-hook.exe', 'uninstall.exe')) {
        Assert-True (Test-Path (Join-Path $installDir $file)) "The update removed $file."
    }
    Assert-True ((Get-InstallLocation) -eq "`"$installDir`"") 'The update changed the recorded install location.'
    Write-Host '   updated: nothing removed, the uninstall entry unchanged'

    if ($Start) {
        Write-Step 'Starting the installed app in an empty data folder'
        $dataDir = Join-Path $installDir 'smoke-data'
        New-Item -ItemType Directory -Force -Path $dataDir | Out-Null
        $app = [System.Diagnostics.ProcessStartInfo]::new((Join-Path $installDir "$productName.exe"))
        $app.UseShellExecute = $false
        $app.Environment['RETINUE_DB_PATH'] = Join-Path $dataDir 'retinue.db'
        $app.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $dataDir 'webview'
        $process = [System.Diagnostics.Process]::Start($app)
        # The app runs its daemon from a copy of its own, named retinued-<id>.exe, as its child.
        $findDaemon = { Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id)" | Where-Object { $_.Name -like 'retinued*' } | Select-Object -First 1 }
        try {
            $daemon = $null
            $deadline = (Get-Date).AddSeconds(120)
            while ((Get-Date) -lt $deadline) {
                Assert-True (-not $process.HasExited) 'The app closed by itself.'
                $daemon = & $findDaemon
                if ($daemon -and (Test-Path (Join-Path $dataDir 'retinue.db'))) { break }
                Start-Sleep -Milliseconds 500
            }
            Assert-True ($null -ne $daemon) 'The app opened without its daemon.'
            Assert-True (Test-Path (Join-Path $dataDir 'retinue.db')) 'The daemon started but made no database.'
            Start-Sleep -Seconds 5
            $still = & $findDaemon
            Assert-True ($still -and $still.ProcessId -eq $daemon.ProcessId) 'The daemon started and then stopped.'
            Write-Host '   started: the app is running and its daemon is up'
        } finally {
            if (-not $process.HasExited) { & taskkill.exe /T /F /PID $process.Id | Out-Null; $process.WaitForExit(15000) | Out-Null }
        }
    }

    # The stock template never creates, moves or deletes a shortcut on an update,
    # nor creates one in a silent install (/NS is on for both). An existing
    # shortcut belongs to the owner's real install and must be untouched.
    if ($null -ne $desktopLinkTime) {
        Assert-True (Test-Path $desktopLink) 'The install or update deleted the desktop shortcut.'
        Assert-True ((Get-Item $desktopLink).LastWriteTimeUtc -eq $desktopLinkTime) 'The install or update rewrote the desktop shortcut.'
        Write-Host '   shortcut: the existing desktop shortcut was left alone'
    } else {
        Assert-True (-not (Test-Path $desktopLink)) 'A silent install created a desktop shortcut it should not have.'
        Write-Host '   shortcut: none existed and none was created'
    }

    Write-Step 'Uninstalling the temporary copy'
    $code = Invoke-Installer (Join-Path $installDir 'uninstall.exe') @('/S')
    Assert-True ($code -eq 0) "The silent uninstall exited with $code."
    $deadline = (Get-Date).AddSeconds(60)
    while (((Test-Path (Join-Path $installDir "$productName.exe")) -or ($null -ne (Get-InstallLocation))) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 250
    }
    Assert-True (-not (Test-Path (Join-Path $installDir "$productName.exe"))) 'The uninstaller left the app executable in place.'
    Assert-True ($null -eq (Get-InstallLocation)) 'The uninstaller left the Add or remove programs entry.'
    if ($null -ne $desktopLinkTime) {
        Assert-True (Test-Path $desktopLink) 'The uninstaller deleted a desktop shortcut that points at another install.'
    }
    Write-Host '   uninstalled: the app and the registry entry are gone'

    Write-Step 'The installer, its update path and its uninstaller all work'
} finally {
    # Remove what the run wrote, then put back exactly what was there.
    if ($null -eq $savedRun) {
        & reg.exe delete $runKey /v $productName /f 2>$null | Out-Null
    } else {
        & reg.exe add $runKey /v $productName /t REG_SZ /d "$savedRun" /f | Out-Null
    }
    foreach ($key in $keys) {
        if (Test-Path "Registry::$key") {
            & reg.exe delete "$key" /f | Out-Null
        }
        $file = $savedKeys[$key]
        if ($file -and (Test-Path $file)) {
            & reg.exe import "$file" | Out-Null
            Remove-Item $file -Force
        }
    }
    if (-not $Keep) {
        Remove-Item $installDir -Recurse -Force -ErrorAction SilentlyContinue
    } else {
        Write-Host "Kept $installDir"
    }
}
