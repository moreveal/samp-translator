# Run once after cargo test --show-output and again after the hidden DX9 fixture.
[CmdletBinding(DefaultParameterSetName='Verify')]
param(
    [Parameter(Mandatory, ParameterSetName='Verify')][string]$Log,
    [Parameter(ParameterSetName='Verify')][string]$PreviewRoot,
    [Parameter(Mandatory, ParameterSetName='List')][switch]$ListCases,
    [string]$Checklist = "$PSScriptRoot/../docs/REGRESSION.md"
)
$ErrorActionPreference = 'Stop'

# Keep a release floor independent of the prose. Removing a table row must
# not silently waive a shipped regression. New named cases apply immediately.
$baseline = @'
1.1 native::tests::editor_preserves_ansi_and_unicode_characters surfaces::tests::opt_in_and_input_validation st_check_editor
1.1 client::r3_label_snapshot surfaces::tests::last_label_cancels_only_its_visible_work
1.1 menu_tests::pears_reorder_replace_and_reopen surfaces::tests::reconnect_discards_in_flight_dialog_and_draft
1.1 service::tests::lexical_digits_do_not_authorize_unrelated_numbers service::tests::offline_routes_and_exit
1.2 surfaces::tests::opt_in_and_input_validation service::tests::offline_routes_and_exit
1.5 service::tests::offline_routes_and_exit menu_tests::timer_price_score_replay
1.5 surfaces::tests::thirty_live_clocks_keep_current_fields_without_new_requests surfaces::tests::countdown_first_draw_uses_current_bytes_even_during_queue_contention
1.5 alignment::tests::protected_digits_require_separate_complete_links pears_preserves_all_bytes_and_fields
1.6 native::tests::settings_round_trip preferences::tests::separate_profiles service::tests::offline_routes_and_exit
1.7 pipeline::tests::protected_commands_do_not_reach_the_engine surfaces::tests::opt_in_and_input_validation st_check_editor
1.7 surfaces::tests::consecutive_bubbles_use_each_native_byte_length
1.8 service::tests::interrupted_worker_extraction surfaces::tests::missing_worker_rejects_an_unfinished_draft
1.9 service::tests::offline_routes_and_exit korean_and_outgoing_limits menu_key_is_literal
1.9 surfaces::tests::dxut_preserves_foreign_original_without_translation pipeline::tests::failed_numeric_link_keeps_reordered_styles_on_both_sides pipeline::score_replay::exact_pair_byte_links_replay
1.9 surfaces::labels::tests::background_share_reuse_and_cancellation surfaces::tests::subscribers_expire_independently preferences::tests::separate_profiles
1.9 surfaces::tests::shared_admission_preserves_revisions_and_reuses_one_decoded_request surfaces::tests::pool_under_chat_load
1.9 menu_tests::chat_history_replays_original_across_routes menu_tests::colored_player_tablist_uses_native_column_stops pears_protected_values
1.9 surfaces::tests::last_label_cancels_only_its_visible_work surfaces::tests::label_values_follow_the_current_subscription
1.9 pipeline::tests::compact_commands_keep_exact_boundaries surfaces::tests::r3_label_draw_preserves_attachments_and_visibility_inputs
'@
$versions = @{}
$required = @{}
foreach ($line in Get-Content -LiteralPath $Checklist -Encoding utf8) {
    if ($line -notmatch '^\s*\|\s*1\.[0-9]\s*\|') { continue }
    $columns = $line.Split('|').Trim()
    if ($columns.Count -ne 5 -or !$columns[2] -or !$columns[3]) { throw "Malformed release row: $line" }
    $versions[$columns[1]] += " $($columns[3])"
    foreach ($case in [regex]::Matches($columns[3], '\b[a-z][a-z0-9]*(?:_[a-z0-9]+)+\b')) {
        $required[$case.Value] = $case.Value
    }
}
foreach ($minor in 0..9) {
    if (!$versions["1.$minor"]) { throw "Missing regression entry for 1.$minor" }
}
foreach ($row in $baseline -split '\r?\n') {
    $version, $names = $row -split ' '
    foreach ($name in $names) {
        $short = ($name -split '::')[-1]
        if ($versions[$version] -cnotmatch "\b$short\b") { throw "Missing $version checklist case: $short" }
        $required[$short] = $name
    }
}
if ($versions['1.4'] -notmatch 'DX9 checks 18[–-]35' -or $versions['1.9'] -notmatch 'DX9 checks 7 and 13') {
    throw 'Missing DX9 tooltip or language selection scenarios in the checklist'
}
# st_check_editor is a native callback. Only a completed DX9 run covers it.
$required.Remove('st_check_editor')
foreach ($test in @('independent_processes_promote_then_reuse_the_same_translation',
                     'large_answers_fill_and_reopen_all_partitions',
                     'a_large_cold_answer_wakes_the_session_without_issuing_a_translation',
                     'a_retracted_streamed_row_never_becomes_a_disk_candidate',
                     'restored_answers_replay_live_values_and_cpu_never_sends_a_warm_query',
                     'llm_only_detaches_complete_numeric_fields_and_never_uses_changed_commands',
                     'warm_dialog_sends_only_new_cells_with_the_original_heading',
                     'opt_out_and_clear_isolate_servers_and_reject_late_results')) {
    $required[$test] = "memory::tests::$test"
}
if ($ListCases) { return ($required.Values | Sort-Object) }

# Cargo writes suite names to stderr, outside the tee'd release log. Identify
# each required suite by its tests, independent of order and build hashes.
$passed = @{}
$running = $false
$suite = 0
foreach ($line in Get-Content -LiteralPath $Log -Encoding utf8) {
    if ($line -cmatch '^running (\d+) tests?$') {
        if ($running) { throw 'Incomplete Rust test suite before the next suite' }
        $running = $true
        $listing = $true
        $declared = [int]$Matches[1]
        $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        $suite++
    } elseif ($line -ceq 'successes:') {
        # Captured stdout may itself contain Rust-looking test names.
        $listing = $false
    } elseif ($line -cmatch '^test result: ') {
        if (!$running -or $line -cnotmatch '^test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;') {
            throw "Unexpected Rust test summary: $line"
        }
        if ([int]$Matches[1] -ne $declared -or $seen.Count -ne $declared) {
            throw "Incomplete Rust suite $suite. Expected $declared results and saw $($seen.Count)."
        }
        foreach ($name in $seen) {
            if ($passed.ContainsKey($name)) { throw "Duplicate Rust result: $name" }
            $passed[$name] = $suite
        }
        $running = $false
    } elseif ($line -cmatch '^test ((?:\w+::)*\w+) \.\.\. ok$') {
        if (!$running -or !$listing) { throw "Test result outside the Rust test listing: $line" }
        if (!$seen.Add($Matches[1])) { throw "Duplicate Rust result: $line" }
    }
}
if ($running) { throw 'Incomplete Rust test suite at the end of the release log' }
$roots = @('native::tests::settings_round_trip', 'menu_key_is_literal', 'pears_protected_values')
$ids = @($roots | ForEach-Object { $passed[$_] } | Where-Object { $_ } | Sort-Object -Unique)
if ($ids.Count -ne 3) { throw 'Expected separate ASI, samp-text and Unicode integration test suites' }
foreach ($name in $required.Values) {
    $matchesFound = @($passed.Keys | Where-Object { $_ -ceq $name -or $_.EndsWith("::$name", [StringComparison]::Ordinal) })
    if ($matchesFound.Count -ne 1) { throw "Missing or ambiguous regression result: $name" }
    $actual = $matchesFound[0]
    if ($name.Contains('::') -and ($actual -cne $name -or $passed[$actual] -ne $passed[$roots[0]])) {
        throw "Unexpected regression suite: $actual"
    }
    if ($name -in 'korean_and_outgoing_limits','pears_preserves_all_bytes_and_fields','pears_protected_values' -and
        ($actual -cne $name -or $passed[$actual] -ne $passed[$roots[2]])) {
        throw "Unexpected Unicode integration suite: $actual"
    }
}
Write-Output "Verified $($required.Count) distinct regression tests from the release checklist."
if (!$PreviewRoot) { return }

# The editor, language pickers and tooltip calls run inside --check. Validate
# artifacts from this run only. Manual client checks remain outside this gate.
$start = (Get-Item -LiteralPath $Log).LastWriteTimeUtc
function Get-CurrentPreviewFile([string]$Name) {
    $file = Get-Item -LiteralPath (Join-Path $PreviewRoot $Name)
    if ($file.PSIsContainer -or $file.LastWriteTimeUtc -lt $start) { throw "Stale preview evidence: $Name" }
    return $file
}
$report = Get-Content -LiteralPath (Get-CurrentPreviewFile 'check.txt').FullName -Encoding utf8 -Raw
if ($report -notmatch '/shop\b' -or $report -notmatch '500\$' -or $report -notmatch 'аэропорт') {
    throw 'Incomplete command, number or translation in DX9 report'
}
$frames = @(Get-Content -LiteralPath (Get-CurrentPreviewFile 'frame-times-us.txt').FullName)
if ($frames.Count -ne 100 -or ($frames -notmatch '^[1-9]\d*$')) { throw 'Incomplete DX9 frame samples' }
$captures = @('preview','menu','paused','draft','command-draft','command-id','waiting','download','languages',
              'language-detecting','language-long-ru','automatic-language','compact-menu','your-language','menu-original','menu-draft','locale','online','yandex-free','yandex-cloud','openai','connections','connections-local','path-settings',
              'menu-zh-selected','menu-zh-restored','menu-zh-font-fallback','materials',
              'dictionary','dictionary-ru','dictionary-edit','dictionary-translate',
              'dictionary-compact','dictionary-search','dictionary-empty','dictionary-remove',
              'dictionary-menu','dictionary-use','dictionary-settings','dictionary-clear','dictionary-rename','dialog-draft',
              'translation-cache','translation-cache-clear',
              'disabled-label','disabled-bubble','paused-chat','enabled-chat','chat-before','chat-after')
foreach ($language in 'ru','en','uk') {
    foreach ($tip in 'power','swap','model','paused','screen') { $captures += "tip-$language-$tip" }
}
foreach ($capture in $captures) {
    $file = Get-CurrentPreviewFile "$capture.bmp"
    $reader = [IO.BinaryReader]::new($file.OpenRead())
    try {
        $signature = $reader.ReadUInt16()
        $size = $reader.ReadUInt32()
        $reader.BaseStream.Position = 10
        $offset = $reader.ReadUInt32()
        $header = $reader.ReadUInt32()
        $width = $reader.ReadInt32()
        $height = $reader.ReadInt32()
        $planes = $reader.ReadUInt16()
        $bits = $reader.ReadUInt16()
        if ($signature -ne 0x4d42 -or $size -ne $file.Length -or $offset -ne 54 -or $header -ne 40 -or
            $width -le 0 -or $height -ge 0 -or $bits -ne 32 -or $planes -ne 1 -or
            $file.Length -ne (54 - 4L * $width * $height)) { throw "Invalid DX9 capture: $capture" }
        if ($capture -eq 'materials') {
            # Compare the four sign regions after Reset without assuming a specific font rasterizer.
            if ($width -ne 576 -or $height -ne -364) { throw 'Unexpected object material fixture size' }
            $pixels = [IO.File]::ReadAllBytes($file.FullName)
            $signs = foreach ($top in 24,108,192,276) {
                $ink = [Text.StringBuilder]::new()
                for ($y = $top; $y -lt $top + 64; $y += 2) {
                    for ($x = 288; $x -lt 544; $x += 2) {
                        if ($pixels[$offset + 4 * ($y * $width + $x) + 2] -gt 160) {
                            [void]$ink.Append(($y - $top) * 256 + $x).Append(',')
                        }
                    }
                }
                if ($ink.Length -lt 100) { throw "Empty object material at row $top" }
                $ink.ToString()
            }
            if ($signs[0] -ne $signs[2] -or ($signs | Sort-Object -Unique).Count -ne 3) {
                throw 'Expected the same pending and disabled signs, a translation and a different reused slot'
            }
        }
    } finally { $reader.Dispose() }
}
foreach ($pair in @(@('paused-chat','enabled-chat'), @('chat-before','chat-after'),
                     @('translation-cache','translation-cache-clear'))) {
    $before = Get-FileHash -LiteralPath (Get-CurrentPreviewFile "$($pair[0]).bmp").FullName
    $after = Get-FileHash -LiteralPath (Get-CurrentPreviewFile "$($pair[1]).bmp").FullName
    if ($before.Hash -eq $after.Hash) { throw "No visible change between $($pair[0]) and $($pair[1])" }
}
Write-Output "Verified $($captures.Count) fresh DX9 captures, editor completion and 100 frame samples."
