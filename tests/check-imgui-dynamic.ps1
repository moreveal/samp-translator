# Run in an x86 Visual Studio developer shell. No download or game startup.
param([Parameter(Mandatory)][string]$ImGui)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$src = (Resolve-Path -LiteralPath $ImGui).Path
$files = foreach ($unit in 'imgui', 'imgui_draw', 'imgui_tables', 'imgui_widgets') {
    (Resolve-Path -LiteralPath (Join-Path $src "$unit.cpp")).Path
}
$work = New-Item -ItemType Directory -Force "$root/target/imgui-dynamic"
Push-Location -LiteralPath $work.FullName
try {
    & cl.exe /nologo /utf-8 /std:c++17 /EHsc /O1 /MP /MT "/I$src" "/I$root/crates/asi/native" "/I$root/third_party/samp-unicode-renderer/native" `
        /DIMGUI_DISABLE_DEBUG_TOOLS "$PSScriptRoot/imgui-dynamic.cpp" @files `
        user32.lib gdi32.lib imm32.lib /Fe:imgui-dynamic.exe
    if ($LASTEXITCODE) { throw 'Cannot compile the x86 ImGui fixture' }
    & .\imgui-dynamic.exe
    if ($LASTEXITCODE) { throw 'ImGui fixture failed' }
} finally {
    Pop-Location
}
