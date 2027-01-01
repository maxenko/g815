# Hardware check of the release build: bad settings at startup, single instance,
# status calls while running, reload, idle cost, stop. Stop any running copy first.
if (Get-Process g815d -ErrorAction SilentlyContinue) { throw 'Stop the running copy first: g815 stop' }
$d = Join-Path $PSScriptRoot 'target\release'
Copy-Item "$PSScriptRoot\g815.toml" "$d\g815.toml"
$good = [IO.File]::ReadAllText("$d\g815.toml")
[IO.File]::WriteAllText("$d\g815.toml", '[lights')
$p = Start-Process "$d\g815d.exe" -PassThru
Start-Sleep 3
[IO.File]::WriteAllText("$d\g815.toml", $good); Start-Sleep 1
$failed = 0
1..20 | ForEach-Object { & "$d\g815.exe" status | Out-Null; if ($LASTEXITCODE) { $failed++ } }
"status calls while running: $failed of 20 failed"
'--- while running'; & "$d\g815.exe" status
$q = Start-Process "$d\g815d.exe" -PassThru
if ($q.WaitForExit(3000)) { "second copy: exit code $($q.ExitCode)" } else { 'second copy: STILL RUNNING' }
$t = [IO.File]::ReadAllText("$d\g815.toml")
[IO.File]::WriteAllText("$d\g815.toml", $t.Replace('"e5ff00"', '"oops"')); Start-Sleep 1
[IO.File]::WriteAllText("$d\g815.toml", $t); Start-Sleep 1
$p.Refresh(); $c = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 32; $p.Refresh()
'--- idle for 32 s: CPU {0:n1} ms, private {1:n1} MB, working set {2:n1} MB, threads {3}, handles {4}' -f `
    ($p.TotalProcessorTime.TotalMilliseconds - $c), ($p.PrivateMemorySize64 / 1MB), ($p.WorkingSet64 / 1MB), $p.Threads.Count, $p.HandleCount
& "$d\g815.exe" stop
if ($p.WaitForExit(4000)) { "exit code $($p.ExitCode)" } else { 'DID NOT EXIT' }
'--- log'; Get-Content "$d\g815.log"
'--- after'; & "$d\g815.exe" status
