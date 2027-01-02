# Run in a Win32 Visual Studio developer shell. The default uses only a
# preverified local copy. -Resume explicitly tests the public release URL.
param(
    [switch]$Resume,
    [ValidateSet('cpu','gpu','online')][string[]]$Captions
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$module = (Resolve-Path "$root/target/preview/SAMPTranslator.asi").Path
$pages = @(
    foreach ($tag in $Captions) {
        foreach ($page in 'food','drinks','return') {
            (Resolve-Path -LiteralPath "$root/target/preview/$page-$tag.txt").Path
        }
    }
)
$unicode = "$root/third_party/samp-unicode-renderer"
$source = "$unicode/target/assets/fonts.bin"
if (!(Test-Path -LiteralPath $source)) {
    $source = Join-Path $env:LOCALAPPDATA 'SAMPUnicode/fonts/fonts-v1.sur'
}
$hash = (Get-Content "$unicode/assets/pack.sha256" -Raw).Trim()
if ((Get-FileHash -LiteralPath $source).Hash -ne $hash) { throw 'Expected a verified local font archive' }
$dir = Join-Path "$root/target/preview/cache-check" ([Guid]::NewGuid().ToString('N'))
$cache = Join-Path $dir 'SAMPUnicode/fonts'
New-Item $cache -ItemType Directory -Force | Out-Null
$pack = Join-Path $cache 'fonts-v1.sur'
if ($Resume) {
    [IO.File]::WriteAllText($pack, 'Prior invalid file')
    $part = [IO.File]::Create("$cache/fonts-v1.part")
    $file = [IO.File]::OpenRead($source)
    try {
        $count = $file.Length - 1MB
        $buffer = [byte[]]::new(1MB)
        while ($count -gt 0) {
            $n = $file.Read($buffer, 0, [Math]::Min($count, $buffer.Length))
            if (!$n) { throw 'Unexpected end of local input' }
            $part.Write($buffer, 0, $n)
            $count -= $n
        }
    } finally { $file.Dispose(); $part.Dispose() }
} else {
    Copy-Item -LiteralPath $source -Destination $pack
}
Push-Location -LiteralPath $dir
try {
    & cl.exe /nologo /std:c++17 /utf-8 /EHsc /O2 /MT "/I$unicode/native" "$PSScriptRoot/unicode-cache.cpp" /Fe:unicode-cache.exe
    if ($LASTEXITCODE) { throw 'Could not build the packaged font test' }
    & .\unicode-cache.exe $module $dir @pages
    if ($LASTEXITCODE) { throw "Packaged font check failed at step $LASTEXITCODE" }
    if ((Get-FileHash -LiteralPath $pack).Hash -ne $hash -or
        @(Get-ChildItem -LiteralPath $cache -File -Force).Count -ne 1) {
        throw 'Expected one verified cache file'
    }
    # Keep one record per run without retaining a full archive in each fixture.
    Remove-Item -LiteralPath $pack
} finally {
    Pop-Location
}
