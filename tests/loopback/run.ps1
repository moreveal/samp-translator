# Run from PowerShell 7. Use a disposable directory and only stock open.mp components.
param(
    [Parameter(Mandatory)][string]$ServerRoot,
    [string]$Compiler,
    [ValidateRange(1024,65535)][int]$Port = 17777,
    [switch]$Serve
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $ServerRoot).Path
if (!$Compiler) { $Compiler = Join-Path $root 'qawno/pawncc.exe' }
$compilerPath = (Resolve-Path -LiteralPath $Compiler).Path
$include = Join-Path (Split-Path $compilerPath) 'include'
$run = Join-Path $PSScriptRoot "../../target/loopback/$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path "$run/components","$run/gamemodes","$run/scriptfiles" | Out-Null
$run = (Resolve-Path $run).Path
Write-Host "Fixture files in $run"
Copy-Item -LiteralPath "$root/omp-server.exe" -Destination $run
foreach ($component in 'Classes','Console','Dialogs','LegacyNetwork','Menus','Objects','Pawn','TextDraws','TextLabels','Timers','Vehicles') {
    Copy-Item -LiteralPath "$root/components/$component.dll" -Destination "$run/components"
}
$codec = [Text.Encoding]::GetEncoding(1251, [Text.EncoderFallback]::ExceptionFallback, [Text.DecoderFallback]::ExceptionFallback)
[IO.File]::WriteAllText("$run/translator.pwn", (Get-Content "$PSScriptRoot/translator.pwn" -Raw -Encoding utf8), $codec)
$samples = @(Get-Content "$PSScriptRoot/../../bench/rp.tsv","$PSScriptRoot/../../bench/unseen.tsv" -Encoding utf8 | ForEach-Object {
    $text = ($_ -split "`t")[0]
    if (!$text -or $text.Length -gt 127 -or $text -match '[%"\\\x00-\x1f]') {throw 'Unsupported Pawn fixture string'}
    '"' + $text + '"'
})
if ($samples.Count -lt 48) {throw 'Need at least 48 benchmark lines'}
[IO.File]::WriteAllText("$run/samples.inc", ('new const samples[][128] = {' + "`n" + ($samples -join ",`n") + "`n};`n"), $codec)
# The Pawn file uses CP1251. Numeric byte arrays keep /utf8 independent of that choice.
$utf8 = @($samples | ForEach-Object {
    $bytes = [Text.Encoding]::UTF8.GetBytes($_.Trim('"'))
    if ($bytes.Length -le 127 -and $_ -match '[А-Яа-я]') { '{' + ($bytes -join ',') + ',0}' }
} | Select-Object -First 12)
if ($utf8.Count -ne 12) { throw 'Need twelve UTF-8 chat samples' }
[IO.File]::AppendAllText("$run/samples.inc", ('new const utf8Samples[][128] = {' + "`n" + ($utf8 -join ",`n") + "`n};`n"), $codec)
Push-Location $run
try {
    & $compilerPath translator.pwn "-i$include" "-ogamemodes/translator.amx" *> compile.log
    if ($LASTEXITCODE -or !(Test-Path gamemodes/translator.amx)) { throw "See $run/compile.log" }
    @{
        name = 'SAMP Translator private fixture'
        announce = $false
        enable_query = $false
        max_players = 2
        logging = @{log_chat=$false}
        network = @{bind='127.0.0.1'; port=$Port; allow_037_clients=$true}
        pawn = @{main_scripts=@('translator 1'); side_scripts=@(); legacy_plugins=@()}
        rcon = @{enable=$false}
        artwork = @{enable=$false}
    } | ConvertTo-Json -Depth 4 | Set-Content config.json -Encoding utf8
    $info = [Diagnostics.ProcessStartInfo]::new("$run/omp-server.exe")
    $info.WorkingDirectory = $run
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $server = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $server.StandardOutput.ReadToEndAsync()
        $stderr = $server.StandardError.ReadToEndAsync()
        $deadline = [DateTime]::UtcNow.AddSeconds(12)
        do {
            Start-Sleep -Milliseconds 400
            if ($server.HasExited) {throw "Server exited. See $run/server.log"}
            $ready = (Test-Path log.txt) -and (Select-String -Quiet -Path log.txt -SimpleMatch 'Translator fixture ready')
        } until ($ready -or [DateTime]::UtcNow -gt $deadline)
        $bindings = @(Get-NetUDPEndpoint -OwningProcess $server.Id -ErrorAction SilentlyContinue)
        if (!$ready -or $bindings.Count -ne 1 -or $bindings[0].LocalAddress -ne '127.0.0.1' -or $bindings[0].LocalPort -ne $Port) {
            throw "Fixture startup or loopback verification failed. See $run/server.log"
        }
        Write-Host "Fixture ready on 127.0.0.1:$Port"
        if ($Serve) { Read-Host 'Press Enter to stop the private fixture' | Out-Null }
    } finally {
        if (!$server.HasExited) {
            try { $server.StandardInput.WriteLine('exit') }
            finally {
                if (!$server.WaitForExit(4000)) { $server.Kill(); $server.WaitForExit() }
            }
        }
        $stdout.Result, $stderr.Result | Set-Content server.log -Encoding utf8
        $server.Dispose()
    }
} finally { Pop-Location }
