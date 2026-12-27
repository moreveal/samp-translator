# Run the local preview only. Leave installed game processes and files alone.
$ErrorActionPreference = 'Stop'
$stage = (Resolve-Path "$PSScriptRoot/../target/preview").Path
$root = Join-Path $stage 'SAMPTranslator'
$binary = Join-Path $stage 'SAMPTranslator-Test.exe'
$started = [DateTime]::UtcNow
$demo = Start-Process -FilePath $binary -WorkingDirectory $stage -ArgumentList '--check' -WindowStyle Hidden -PassThru
if (!$demo.WaitForExit(240000)) {
    throw "Preview PID $($demo.Id) exceeded four minutes. Check $root/status.txt"
}
if ($demo.ExitCode -ne 0) {
    $status = Get-Content "$root/status.txt" -ErrorAction SilentlyContinue
    throw "DX9 check failed ($($demo.ExitCode)) $status. Previous player files are unchanged."
}
$settings = Get-Item -LiteralPath (Join-Path $root 'test-zh-settings.txt')
if ($settings.LastWriteTimeUtc -lt $started) { throw 'Saved Chinese menu settings are stale' }
$restart = Start-Process -FilePath $binary -WorkingDirectory $stage -ArgumentList '--check-zh-restart' -WindowStyle Hidden -PassThru
if (!$restart.WaitForExit(30000)) {
    throw "Preview restart PID $($restart.Id) exceeded 30 seconds. Check $root/status.txt"
}
if ($restart.ExitCode -ne 0) {
    $status = Get-Content "$root/status.txt" -ErrorAction SilentlyContinue
    throw "DX9 Chinese menu restart failed ($($restart.ExitCode)) $status"
}
$watch = [Diagnostics.Stopwatch]::StartNew()
do {
    $workers = @(Get-Process -Name 'runtime-*' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and (Split-Path $_.Path) -eq $root -and $_.StartTime.ToUniversalTime() -ge $started })
    if (!$workers.Count) { break }
    Start-Sleep -Milliseconds 50
} while ($watch.Elapsed.TotalSeconds -lt 5)
if ($workers.Count) {
    throw "Preview workers still running after exit: $($workers.Id -join ', ')"
}
$file = Get-Item "$root/frame-times-us.txt"
if ($file.LastWriteTimeUtc -lt $started) { throw 'DX9 timing report is stale' }
$samples = @(Get-Content $file.FullName)
if ($samples.Count -ne 100 -or ($samples -notmatch '^[0-9]+$')) {
    throw 'Expected 100 DX9 timing samples'
}
Get-Content "$root/frame-times.txt"
Write-Output "No new preview worker observed after $($watch.ElapsedMilliseconds) ms."
