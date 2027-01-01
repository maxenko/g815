# Installs g815 for the current user and starts it at sign-in. No admin needed.
#   .\install.ps1            install or update
#   .\install.ps1 -Remove    stop it and remove the startup entry and programs
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'g815'
$programs = 'g815.exe', 'g815d.exe', 'g815-designer.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'G815 Designer.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

# The programs sit next to this script in a release, or in target\release after a build.
$from = @($PSScriptRoot, "$PSScriptRoot\target\release") |
    Where-Object { Test-Path "$_\g815d.exe" } | Select-Object -First 1
if (-not $from -and -not $Remove) { throw 'g815d.exe not found. Run: cargo build --release --workspace' }
if (Get-Process g815-designer -ErrorAction SilentlyContinue | Where-Object Path -eq "$dir\g815-designer.exe") {
    throw 'Close the G815 Designer window first.'
}

$old = Get-Process g815d -ErrorAction SilentlyContinue | Where-Object Path -eq "$dir\g815d.exe"
if ($old) {
    & "$dir\g815.exe" stop
    if (-not $old.WaitForExit(5000)) { throw 'The running copy did not stop.' }
}
if ($Remove) {
    Remove-ItemProperty $run -Name g815 -ErrorAction SilentlyContinue
    Remove-Item ($programs + 'g815.log', 'AGENTS.md' | ForEach-Object { "$dir\$_" }) -ErrorAction SilentlyContinue
    Remove-Item $shortcut -ErrorAction SilentlyContinue
    Remove-Item "$dir\webview" -Recurse -ErrorAction SilentlyContinue # the designer's browser cache
    "Removed. Your settings, themes and macros are still in $dir"
    return
}
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item ($programs | ForEach-Object { "$from\$_" }) $dir
Copy-Item (@("$PSScriptRoot\AGENTS.md", "$PSScriptRoot\docs\AGENTS.md") | Where-Object { Test-Path $_ } | Select-Object -First 1) $dir
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
$link.TargetPath = "$dir\g815-designer.exe"
$link.Save()
if (-not (Test-Path "$dir\g815.toml")) { Copy-Item "$PSScriptRoot\g815.toml" $dir }
if (-not (Test-Path "$dir\themes")) { Copy-Item "$PSScriptRoot\themes" $dir -Recurse } # some to start with
Set-ItemProperty $run -Name g815 -Value "`"$dir\g815d.exe`""
Start-Process "$dir\g815d.exe"
Start-Sleep 2
& "$dir\g815.exe" status
"Startup: $((Get-ItemProperty $run).g815)"
"Settings: $dir\g815.toml"
"Designer: in the Start menu as G815 Designer"
