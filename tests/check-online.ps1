# Requires the local Cargo cache, client fixtures and release toolchain.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:CARGO_NET_OFFLINE = 'true'
$env:SAMP_CLIENTS = (Resolve-Path target/clients).Path
$env:SAMP_TEST_ROOT = (Resolve-Path target).Path
$env:SAMP_WORKER = "$PWD/target/x86_64-pc-windows-msvc/release/samp-worker.exe"
function Invoke-OnlineCargo {
    & cargo @args
    if ($LASTEXITCODE) {throw 'Online contract check failed'}
}
Invoke-OnlineCargo test --locked --release --target x86_64-pc-windows-msvc -p samp-worker --bin samp-worker online:: '--' --show-output
Invoke-OnlineCargo build --locked --release --target x86_64-pc-windows-msvc -p samp-worker
Invoke-OnlineCargo test --locked --release --target i686-pc-windows-msvc -p samp-asi --lib '--' online:: service::batch:: --include-ignored --show-output
Get-FileHash $env:SAMP_WORKER | Format-List Hash
