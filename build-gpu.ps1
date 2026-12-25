$ErrorActionPreference='Stop'
$root=Join-Path $PSScriptRoot 'target'
$cache=Join-Path $root 'gpu-cache'
New-Item -ItemType Directory -Force $cache | Out-Null
function Get-PinnedArchive($file,$url,$sha){
    if(!(Test-Path -LiteralPath $file)){curl.exe -fsSL --retry 2 -o $file $url}
    if((Get-FileHash -LiteralPath $file).Hash -ne $sha){throw "Checksum mismatch $file"}
}
Get-PinnedArchive "$root/ct.zip" 'https://codeload.github.com/OpenNMT/CTranslate2/zip/refs/tags/v4.9.5' '2D4965391EBDE343470E07A9FCAA5902359196FDB522098CE7DD36BA0B8C2DBA'
Get-PinnedArchive "$cache/ct.zip" 'https://files.pythonhosted.org/packages/f7/44/f311bc59a9becde064aae295e338ac3a815660275bc02e7003ab6f26e8bb/ctranslate2-4.9.5-cp311-cp311-win_amd64.whl' '264faccb1271ee5e3c353d0807fe465e6cc10b393c77d3b4dd18fd039dfa935f'
$vs=& "${env:ProgramFiles(x86)}/Microsoft Visual Studio/Installer/vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if(!$vs){throw 'MSVC x64 tools required'}
Push-Location $cache
try{
    tar.exe -xf ../ct.zip CTranslate2-4.9.5/include
    if($LASTEXITCODE){throw 'headers'}
    tar.exe -xf ct.zip ctranslate2/ctranslate2.dll
    if($LASTEXITCODE){throw 'dll'}
    $tools=(Get-ChildItem "$vs/VC/Tools/MSVC" -Directory | Sort-Object Name -Descending|Select-Object -First 1).FullName
    $exports=& "$tools/bin/Hostx64/x64/dumpbin.exe" /exports ctranslate2/ctranslate2.dll
    @('LIBRARY ctranslate2.dll','EXPORTS')+@($exports|ForEach-Object { if($_ -match '^\s*\d+\s+[A-F0-9]+\s+[A-F0-9]+\s+(\?\S+)' -and $Matches[1].Contains('ctranslate2')){$Matches[1]} }) |Set-Content -Encoding ascii ct.def
    $env:ST_DEV="$vs/VC/Auxiliary/Build/vcvars64.bat"
    $env:ST_CPP="$PSScriptRoot/crates/worker/gpu/bridge.cpp"
    cmd.exe /d /c 'call "%ST_DEV%" >nul && lib /nologo /machine:x64 /def:ct.def /out:ct.lib && cl /nologo /utf-8 /MD /EHsc /std:c++17 /O2 /LD /I CTranslate2-4.9.5/include "%ST_CPP%" ct.lib /link /OUT:bridge.dll'
    if($LASTEXITCODE){throw 'GPU bridge'}
    $env:SAMP_BRIDGE=(Resolve-Path bridge.dll).Path
}finally{Pop-Location}
