# Installs g815 for the current user and starts it at sign-in. No admin needed.
#   .\install.ps1            install or update
#   .\install.ps1 -Remove    stop it and remove the startup entry and programs
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'g815'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

# The programs sit next to this script in a release, or in target\release after a build.
$from = @($PSScriptRoot, "$PSScriptRoot\target\release") |
    Where-Object { Test-Path "$_\g815d.exe" } | Select-Object -First 1
if (-not $from -and -not $Remove) { throw 'g815d.exe not found. Run: cargo build --release' }

$old = Get-Process g815d -ErrorAction SilentlyContinue | Where-Object Path -eq "$dir\g815d.exe"
if ($old) {
    & "$dir\g815.exe" stop
    if (-not $old.WaitForExit(5000)) { throw 'The running copy did not stop.' }
}
if ($Remove) {
    Remove-ItemProperty $run -Name g815 -ErrorAction SilentlyContinue
    Remove-Item "$dir\g815.exe", "$dir\g815d.exe", "$dir\g815.log" -ErrorAction SilentlyContinue
    "Removed. Your settings are still in $dir\g815.toml"
    return
}
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item "$from\g815.exe", "$from\g815d.exe" $dir
if (-not (Test-Path "$dir\g815.toml")) { Copy-Item "$PSScriptRoot\g815.toml" $dir }
Set-ItemProperty $run -Name g815 -Value "`"$dir\g815d.exe`""
Start-Process "$dir\g815d.exe"
Start-Sleep 2
& "$dir\g815.exe" status
"Startup: $((Get-ItemProperty $run).g815)"
"Settings: $dir\g815.toml"
