# Moves the G815 from Logitech's LampArray driver to Windows' standard one.
#   .\switch-driver.ps1             back up and remove Logitech's driver
#   .\switch-driver.ps1 -Restore    put the backup back
# This driver also serves Windows Dynamic Lighting on other Logitech devices,
# which stops working for them too. Asks for administrator rights. The keyboard drops out for a few seconds.
param([switch]$Restore)
$backup = Join-Path $PSScriptRoot 'driver-backup'
if ($Restore -and -not (Get-ChildItem $backup -Recurse -Filter *.inf -ErrorAction SilentlyContinue)) {
    throw "No backup found in $backup"
}
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    if (-not $Restore) {
        "This removes Logitech's lighting driver for every Logitech device on this PC."
        'Restoring it from the backup has not been tested yet.'
        if ((Read-Host 'Type yes to go on') -ne 'yes') { return }
    }
    $a = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    if ($Restore) { $a += ' -Restore' }
    Start-Process powershell -Verb RunAs -ArgumentList $a
    return
}
Start-Transcript (Join-Path $PSScriptRoot 'switch-driver.log') | Out-Null
try {
    if ($Restore) {
        pnputil /add-driver "$backup\*.inf" /subdirs /install
        if ($LASTEXITCODE -notin 0, 259, 3010) { throw "Restoring failed (pnputil: $LASTEXITCODE)." }
    } else {
        $packages = @(Get-ChildItem C:\Windows\INF\oem*.inf | Where-Object {
            (Get-Content $_.FullName -Raw) -match '(?m)^\s*CatalogFile\s*=\s*logi_lamparray\.cat' })
        if (-not $packages) { 'Logitech LampArray driver not found, nothing to do.'; return }
        $stamp = Get-Date -Format yyyyMMdd-HHmmss
        foreach ($p in $packages) {
            $to = Join-Path $backup "$stamp\$($p.BaseName)"
            New-Item -ItemType Directory -Force $to | Out-Null
            pnputil /export-driver $p.Name $to
            if ($LASTEXITCODE -or -not (Get-ChildItem $to -Filter *.inf)) { throw "Backup of $($p.Name) failed, nothing more removed." }
        }
        foreach ($p in $packages) {
            pnputil /delete-driver $p.Name /uninstall
            # 3010: done, but Windows needs a restart.
            if ($LASTEXITCODE -notin 0, 3010) { throw "Removing $($p.Name) failed (pnputil: $LASTEXITCODE)." }
        }
        pnputil /scan-devices
    }
    Start-Sleep 5
    'Keyboard driver now:'
    Get-CimInstance Win32_PnPSignedDriver | Where-Object DeviceID -like 'USB\VID_046D&PID_C33F\*' |
        Format-List DeviceName, DriverProviderName, InfName
    Get-Service logi_lamparray_service -ErrorAction SilentlyContinue | Format-List Name, Status
    'If Windows asked for a restart above, restart to finish.'
} finally {
    Stop-Transcript | Out-Null
    Start-Sleep 8
}
