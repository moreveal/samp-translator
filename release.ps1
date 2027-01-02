#Requires -Version 7.4
param(
    [Parameter(Mandatory)][string]$Version,
    [switch]$Publish,
    [switch]$Resume,
    [string]$Notes
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location $PSScriptRoot
$repo = 'moreveal/samp-translator'
if ($Version -cnotmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$') { throw 'Expected major.minor.patch' }
$title = "SAMP Translator $($Matches[1]).$($Matches[2])"
$tag = "v$Version"
$subject = "chore(release): $tag"
if (git status --porcelain --ignore-submodules=none) { throw 'Commit or set aside local changes first.' }
if ($Notes) { $Notes = (Resolve-Path -LiteralPath $Notes).Path }
if ($Publish) {
    if ((gh repo view --json nameWithOwner --jq .nameWithOwner) -cne $repo) { throw 'Unexpected release repository' }
    $remote = if ((gh config get git_protocol -h github.com) -eq 'ssh') { "git@github.com:$repo.git" } else { "https://github.com/$repo.git" }
    git fetch origin main
    git merge-base --is-ancestor origin/main HEAD
    git push --dry-run $remote HEAD:refs/heads/main
    $renderer = git -C third_party/samp-unicode-renderer rev-parse HEAD
    git -C third_party/samp-unicode-renderer fetch origin main:refs/remotes/origin/main
    git -C third_party/samp-unicode-renderer merge-base --is-ancestor $renderer origin/main
}
if (!$Resume) {
    node scripts/release.mjs prepare $Version
    & ./build-preview.ps1
    node scripts/release.mjs record $Version
    node tests/release.mjs
    node site/build.mjs
    node scripts/release.mjs check $Version
    git add -- Cargo.lock crates/asi/Cargo.toml crates/asi/src/lib.rs crates/asi/native/menu/ui.cpp site/release.json site/README.md README*.md INSTALL*.md docs/ANNOUNCEMENT.zh-CN.md docs/BUILD.md docs/ONLINE.md docs/USAGE.md docs/UNICODE.md
    git diff --cached --check
    git commit -m $subject
}
if ((git log -1 --format=%s) -cne $subject -or (git status --porcelain --ignore-submodules=none)) {
    throw 'Expected a clean release commit'
}
node scripts/release.mjs check $Version
if (!$Publish) { Write-Output "Local release ready. To publish, run ./release.ps1 $Version -Resume -Publish"; return }

$releases = gh api "repos/$repo/releases?per_page=100" | ConvertFrom-Json
$existing = $releases | Where-Object tag_name -CEQ $tag
if ($existing -and !$existing.draft) { throw 'Version already published' }
if (!$existing) {
    $flags = if ($Notes) { @('--notes-file', $Notes) } else { @('--notes', "See the changes since the [previous release](https://github.com/$repo/compare/$(gh api "repos/$repo/releases/latest" --jq .tag_name)...$tag).") }
    gh release create $tag --repo $repo --draft --target main --title $title @flags
    $existing = gh api "repos/$repo/releases?per_page=100" | ConvertFrom-Json | Where-Object tag_name -CEQ $tag
}
if (!$existing.draft -or $existing.name -cne $title -or $existing.prerelease) { throw 'Unexpected draft' }
$metadata = Get-Content site/release.json -Raw | ConvertFrom-Json
foreach ($file in 'SAMPTranslator.asi','SAMPTranslator.zip') {
    $asset = $existing.assets | Where-Object name -CEQ $file
    if ($asset) {
        if ($asset.digest -cne $metadata.digests.$file) { throw "Conflicting draft asset $file" }
        continue
    }
    # Avoid unbounded CLI uploads. Never follow redirects with authorization.
    $uri = "https://uploads.github.com/repos/$repo/releases/$([long]$existing.id)/assets?name=$file"
    $auth = ConvertTo-SecureString (gh auth token --hostname github.com) -AsPlainText -Force
    try {
        $uploaded = Invoke-RestMethod -Uri $uri -Method Post -Authentication Bearer -Token $auth -InFile "dist/$file" -ContentType 'application/octet-stream' -MaximumRedirection 0 -ConnectionTimeoutSeconds 15 -OperationTimeoutSeconds 180 -HttpVersion '1.1'
        if ($uploaded.digest -cne $metadata.digests.$file) { throw "Upload mismatch for $file" }
    } finally { $auth.Dispose() }
}
node scripts/release.mjs draft $Version
git push $remote HEAD:refs/heads/main
git fetch origin main
Write-Output "Track publication and Pages at https://github.com/$repo/actions/workflows/pages.yml"
