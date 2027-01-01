# Moves the G815 from Logitech's LampArray driver to Windows' standard one.
#   .\switch-driver.ps1             back up and remove Logitech's driver
#   .\switch-driver.ps1 -Restore    put the backup back
# This driver also serves Windows Dynamic Lighting on other Logitech devices,
# which stops working for them too. Asks for administrator rights. The keyboard drops out for a few seconds.
param([switch]$Restore)
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    $a = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    if ($Restore) { $a += ' -Restore' }
    Start-Process powershell -Verb RunAs -ArgumentList $a
    return
}
$backup = Join-Path $PSScriptRoot 'driver-backup'
Start-Transcript (Join-Path $PSScriptRoot 'switch-driver.log') | Out-Null
try {
    if ($Restore) {
        pnputil /add-driver "$backup\*.inf" /subdirs /install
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
        foreach ($p in $packages) { pnputil /delete-driver $p.Name /uninstall }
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
