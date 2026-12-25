# Compile only the offline probe against the existing release SDK.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$vs = & "${env:ProgramFiles(x86)}/Microsoft Visual Studio/Installer/vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'MSVC x64 tools required' }
$env:ST_DEV = "$vs/VC/Auxiliary/Build/vcvars64.bat"
$env:ST_SCORE = (Resolve-Path bench/score_gpu.cpp).Path
Push-Location target/gpu-cache
try {
    cmd.exe /d /c 'call "%ST_DEV%" >nul && cl /nologo /utf-8 /MD /EHsc /std:c++17 /O2 /LD /I CTranslate2-4.9.5/include "%ST_SCORE%" ct.lib /link /OUT:score_gpu.dll'
    if ($LASTEXITCODE) {throw 'Scoring bridge failed'}
} finally { Pop-Location }
$env:PYTHONPATH = (Resolve-Path target/audit2/lib).Path
python -B -X utf8 bench/score_gpu.py
if ($LASTEXITCODE) {throw 'Scoring failed'}
