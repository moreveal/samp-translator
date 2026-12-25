$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
if(!$env:SAMP_CLIENTS){$env:SAMP_CLIENTS=(Resolve-Path target/clients).Path}
. ./build-gpu.ps1
function Invoke-CargoChecked {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "Cargo failed" }
}
$env:RUSTFLAGS='-C target-feature=+crt-static'
$target='i686-pc-windows-msvc'
Invoke-CargoChecked test --locked --release --target x86_64-pc-windows-msvc -p samp-worker
Invoke-CargoChecked build --locked --release --target x86_64-pc-windows-msvc -p samp-worker
$env:SAMP_WORKER=(Resolve-Path target/x86_64-pc-windows-msvc/release/samp-worker.exe).Path
Invoke-CargoChecked build --locked --release --target $target -p samp-asi --lib --example preview
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item "target/$target/release/samp_asi.dll" dist/SAMPTranslator.asi
Copy-Item "target/$target/release/examples/preview.exe" dist/SAMPTranslator-Test.exe
$env:SAMP_TEST_ASI=(Resolve-Path dist/SAMPTranslator.asi).Path
$env:SAMP_TEST_ROOT=(Resolve-Path target).Path
Invoke-CargoChecked test --locked --release --target $target -p samp-asi -p samp-text '--' --include-ignored --nocapture

$demo=Start-Process -FilePath (Resolve-Path dist/SAMPTranslator-Test.exe) -ArgumentList '--check' -WindowStyle Hidden -PassThru -Wait
if($demo.ExitCode -ne 0){throw "DX9 check failed ($($demo.ExitCode))"}
Copy-Item PREVIEW.md dist/PREVIEW.md
Copy-Item THIRD-PARTY.txt dist/THIRD-PARTY.txt
Compress-Archive -Path dist/SAMPTranslator.asi,dist/SAMPTranslator-Test.exe,dist/PREVIEW.md,dist/THIRD-PARTY.txt -DestinationPath dist/SAMPTranslator-Preview.zip -Force

Compress-Archive -Path dist/SAMPTranslator.asi,dist/PREVIEW.md,dist/THIRD-PARTY.txt -DestinationPath dist/SAMPTranslator-2.0-beta.10.zip -Force
$archive='dist/SAMPTranslator-2.0-beta.10.zip'
Expand-Archive -LiteralPath $archive -DestinationPath target/package-check -Force
foreach($file in 'SAMPTranslator.asi','PREVIEW.md','THIRD-PARTY.txt'){
    if((Get-FileHash "target/package-check/$file").Hash -ne (Get-FileHash "dist/$file").Hash){throw "Wrong archive content: $file"}
}
"$((Get-FileHash $archive).Hash.ToLowerInvariant())  SAMPTranslator-2.0-beta.10.zip" |Set-Content "$archive.sha256" -Encoding ascii
