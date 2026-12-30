# Self-contained release gate tests. No compiler, client or previous preview required.
$ErrorActionPreference = 'Stop'
$gate = Join-Path $PSScriptRoot 'check-regression.ps1'
$docs = Get-Content "$PSScriptRoot/../docs/REGRESSION.md" -Encoding utf8 -Raw
$cases = @(& $gate -ListCases)
$integration = @('pears_preserves_all_bytes_and_fields','korean_and_outgoing_limits','pears_protected_values')
$library = @('menu_key_is_literal')
$asi = @($cases | Where-Object { $_ -notin ($integration + $library) })

function New-SuiteLog([string[]]$Names) {
    $count = $Names.Count
    "running $count tests"
    foreach ($name in $Names) { "test $name ... ok" }
    'successes:'
    "test result: ok. $count passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s"
}
# Shuffle suites relative to cargo's customary order.
$good = @(New-SuiteLog $integration; New-SuiteLog $library; New-SuiteLog $asi)
$target = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../target'))
$directory = Join-Path $target ('regression-' + [guid]::NewGuid().ToString('N'))
$log = Join-Path $directory 'release.log'
$table = Join-Path $directory 'table.md'
function Assert-GateFailure([string]$Expected, [string[]]$Lines = $good, [string]$Markdown = $docs, [switch]$Native) {
    Set-Content -LiteralPath $table -Value $Markdown -Encoding utf8
    Set-Content -LiteralPath $log -Value $Lines -Encoding utf8
    [IO.File]::SetLastWriteTimeUtc($log, $stamp)
    $arguments = @{Log=$log; Checklist=$table}
    if ($Native) { $arguments.PreviewRoot = $directory }
    try {
        $null = & $gate @arguments
    } catch {
        if ($_.Exception.Message -notmatch $Expected) { throw }
        return
    }
    throw "Gate accepted invalid evidence. Expected '$Expected'."
}
$stamp = [DateTime]::UtcNow.AddMinutes(-2)
$null = New-Item -ItemType Directory -Path $directory
try {
    Set-Content -LiteralPath $log -Value $good -Encoding utf8
    & $gate -Log $log
    Assert-GateFailure 'separate ASI' @(New-SuiteLog $asi; New-SuiteLog $library)
    Assert-GateFailure 'Incomplete Rust test suite' $good[0..($good.Count - 2)]
    Assert-GateFailure 'outside the Rust test listing' ($good + 'test invented_case ... ok')
    Assert-GateFailure 'outside the Rust test listing' ($good -replace '^successes:$', "successes:#NL#test invented_case ... ok" -split '#NL#')
    Assert-GateFailure 'Unexpected Rust test summary' ($good -replace '0 failed;', '1 failed;')
    Assert-GateFailure 'Unexpected Rust test summary' ($good -replace '0 ignored;', '1 ignored;')
    Assert-GateFailure 'Incomplete Rust suite' ($good -notmatch 'test client::r3_label_snapshot ')
    Assert-GateFailure 'Duplicate Rust result' ($good -replace 'client::r3_label_snapshot', 'native::tests::settings_round_trip')
    Assert-GateFailure 'Missing or ambiguous' ($good -replace 'client::r3_label_snapshot', 'wrong::r3_label_snapshot')
    Assert-GateFailure 'Missing 1.7 checklist case' -Markdown ($docs.Replace('consecutive_bubbles_use_each_native_byte_length',''))
    Assert-GateFailure 'Missing 1.1 checklist case' -Markdown ($docs.Replace('st_check_editor',''))
    Assert-GateFailure 'Missing DX9 tooltip' -Markdown ($docs.Replace('DX9 checks 7 and 13','DX9'))
    Assert-GateFailure 'Missing or ambiguous' -Markdown ($docs.Replace('r3_label_snapshot','r3_label_snapshot and new_required_case'))

    # The fixture writer uses a 54-byte header followed by top-down BGRA pixels.
    # This tiny synthetic image exercises the format checks without a device.
    $bmp = [byte[]]::new(58)
    foreach ($field in @(@(0,0x4d42),@(2,58),@(10,54),@(14,40),@(18,1),@(22,-1),@(26,0x00200001))) {
        [BitConverter]::GetBytes([int]$field[1]).CopyTo($bmp, $field[0])
    }
    $names = @('preview','menu','paused','draft','command-draft','command-id','waiting','download','languages',
               'compact-menu','your-language','menu-original','menu-draft','locale',
               'online','yandex-free','yandex-cloud','openai','connections','connections-local','path-settings',
               'menu-zh-selected','menu-zh-restored','menu-zh-font-fallback','disabled-label','disabled-bubble',
               'paused-chat','enabled-chat','chat-before','chat-after')
    foreach ($lang in 'uk','ru','en') {
        foreach ($tip in 'swap','screen','power','model','paused') { $names += "tip-$lang-$tip" }
    }
    foreach ($name in $names) {
        $bmp[54] = [byte]($name -in 'enabled-chat','chat-after')
        [IO.File]::WriteAllBytes((Join-Path $directory "$name.bmp"), $bmp)
    }
    # The first and third material rows must match. Give the other two distinct widths.
    $signs = [byte[]]::new(54 + 4 * 576 * 364)
    $bmp.CopyTo($signs, 0)
    foreach ($field in @(@(2,$signs.Length),@(18,576),@(22,-364))) {
        [BitConverter]::GetBytes([int]$field[1]).CopyTo($signs, $field[0])
    }
    foreach ($row in 0..3) {
        $start = 54 + 4 * ((24 + 84 * $row) * 576 + 288)
        for ($x = 0; $x -lt @(64,80,64,96)[$row]; $x++) { $signs[$start + 4 * $x + 2] = 255 }
    }
    [IO.File]::WriteAllBytes((Join-Path $directory 'materials.bmp'), $signs)
    Set-Content "$directory/check.txt" 'аэропорт /shop [500$]' -Encoding utf8
    Set-Content "$directory/frame-times-us.txt" (1..100)
    Set-Content -LiteralPath $log -Value $good -Encoding utf8
    [IO.File]::SetLastWriteTimeUtc($log, $stamp)
    & $gate -Log $log -PreviewRoot $directory
    $tip = Join-Path $directory 'tip-en-screen.bmp'
    [IO.File]::SetLastWriteTimeUtc($tip, $stamp.AddMinutes(-1))
    Assert-GateFailure 'Stale preview evidence' -Native
    [IO.File]::WriteAllBytes($tip, $bmp[0..53])
    Assert-GateFailure 'Invalid DX9 capture' -Native
    Set-Content "$directory/frame-times-us.txt" (1..99)
    Assert-GateFailure 'Incomplete DX9 frame samples' -Native
    Set-Content "$directory/check.txt" 'аэропорт' -Encoding utf8
    Assert-GateFailure 'Incomplete command' -Native
    Write-Output 'Regression gate rejected missing, conflicting, stale and incomplete evidence.'
} finally {
    $resolved = (Resolve-Path -LiteralPath $directory).Path
    if ([IO.Path]::GetDirectoryName($resolved) -eq $target -and
        [IO.Path]::GetFileName($resolved) -match '^regression-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
