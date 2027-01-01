# Builds dist\g815-<version>-windows-x64.zip with its checksum and license notices.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try { # until the end, to return to the folder it was started from

# Keep this PC's folder names, and so the user name, out of the programs.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$before = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$PSScriptRoot=g815" -join [char]0x1f
try { cargo build --release --locked --workspace } finally { $env:CARGO_ENCODED_RUSTFLAGS = $before }
if ($LASTEXITCODE) { throw 'build failed' }
foreach ($exe in 'g815', 'g815d', 'g815-designer') {
    $bytes = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes("$PSScriptRoot\target\release\$exe.exe"))
    foreach ($path in $cargo, $env:USERPROFILE, $PSScriptRoot) {
        if ($bytes.IndexOf($path, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$exe.exe contains $path" }
    }
}
$meta = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
$app = $meta.packages | Where-Object name -eq 'g815'
$name = "g815-$($app.version)-windows-x64"
$out = "dist\$name"
if (Test-Path $out) { Remove-Item -Recurse $out }
New-Item -ItemType Directory $out, $out\docs | Out-Null
Copy-Item target\release\g815.exe, target\release\g815d.exe, target\release\g815-designer.exe, g815.toml, install.ps1, switch-driver.ps1, README.md, docs\AGENTS.md, LICENSE $out
Copy-Item themes $out\themes -Recurse
Copy-Item docs\images $out\docs\images -Recurse # for the README

$used = cargo tree --workspace --prefix none --edges normal --locked --target x86_64-pc-windows-msvc --format '{p}' |
    ForEach-Object { ($_ -split ' ')[0] } | Sort-Object -Unique
$notices = foreach ($p in $meta.packages | Where-Object { $_.name -in $used -and $_.name -notin 'g815', 'g815-designer' } | Sort-Object name) {
    $files = Get-ChildItem (Split-Path $p.manifest_path) -File | Where-Object Name -match '^(LICEN[CS]E|COPYING|NOTICE)'
    # These crates leave their license in their repository.
    if (-not $files -and $p.name -like 'webview2-com*') { $files = Get-Item licenses\webview2-com.txt }
    if (-not $files) { throw "No license file found for $($p.name)" }
    "==== $($p.name) $($p.version) ($($p.license)) ===="
    foreach ($f in $files) { "-- $($f.Name) --"; Get-Content $f.FullName -Raw }
}
# Rust's standard library is linked into the programs too.
$rust = Join-Path (rustc --print sysroot) 'share\doc\rust'
$notices += "==== Rust standard library (MIT OR Apache-2.0) ====", (Get-Content licenses\rust.txt -Raw)
$notices | Out-File "$out\THIRD-PARTY-LICENSES.txt" -Encoding utf8
Compress-Archive "$out\*" "dist\$name.zip" -Force
[IO.File]::WriteAllText("$PSScriptRoot\dist\$name.zip.sha256", "$((Get-FileHash "dist\$name.zip").Hash.ToLower())  $name.zip`n")

# The installer, if Inno Setup 6 is here. Releases need it, so GitHub insists.
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
$setup = "dist\g815-$($app.version)-setup.exe"
if ($iscc) {
    & $iscc /Qp "/DVersion=$($app.version)" "/DFiles=$out" installer.iss
    if ($LASTEXITCODE) { throw 'building the installer failed' }
    [IO.File]::WriteAllText("$PSScriptRoot\$setup.sha256", "$((Get-FileHash $setup).Hash.ToLower())  $(Split-Path $setup -Leaf)`n")
} elseif ($env:CI) { throw 'Inno Setup 6 was not found' } else { Write-Warning 'No installer was built. It needs Inno Setup 6.' }
Get-ChildItem $out, "dist\$name.zip*", "$setup*" | Select-Object Name, Length

} finally { Pop-Location }
