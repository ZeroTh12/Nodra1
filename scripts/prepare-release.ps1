#requires -Version 5.1
<#
.SYNOPSIS
    Prepares a version bump and changelog section for the next Nodra release.

.DESCRIPTION
    Updates the workspace version in Cargo.toml, synchronises Cargo.lock, and moves the
    CHANGELOG.md "Unreleased" entries under the new version heading (leaving a fresh
    "Unreleased" section). With no switches besides -Part/-Version, runs the local
    verification suite (UI build/typecheck/tests, Rust fmt/clippy/test, locales/contrast).
    It does not commit, tag or push: the exact git commands are printed at the end.
    Pushing the v<version> tag then triggers the Release GitHub Actions workflow.

.EXAMPLE
    ./scripts/prepare-release.ps1 -Part minor
    ./scripts/prepare-release.ps1 -Version 0.5.0-beta.1 -SkipChecks
#>
[CmdletBinding(DefaultParameterSetName = 'Part')]
param(
    [Parameter(ParameterSetName = 'Version', Mandatory = $true)]
    [string]$Version,
    [Parameter(ParameterSetName = 'Part', Mandatory = $true)]
    [ValidateSet('major', 'minor', 'patch')]
    [string]$Part,
    [switch]$SkipChecks,
    [string]$Cargo = 'cargo',
    [string]$Npm = 'npm',
    [string]$Python = 'python'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$utf8 = New-Object System.Text.UTF8Encoding($false)
$semverPattern = '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?$'

function Run-Step([string]$Label, [scriptblock]$Step) {
    Write-Host "==> $Label"
    & $Step
    if ($LASTEXITCODE -ne 0) { throw "$Label failed (exit $LASTEXITCODE)" }
}

Push-Location -LiteralPath $root
try {
    $cargoTomlPath = Join-Path $root 'Cargo.toml'
    $cargoLockPath = Join-Path $root 'Cargo.lock'
    $changelogPath = Join-Path $root 'CHANGELOG.md'
    $cargoToml = [IO.File]::ReadAllText($cargoTomlPath, [Text.Encoding]::UTF8)
    $match = [regex]::Match($cargoToml, '(?m)^version = "([^"]+)"')
    if (-not $match.Success) { throw 'Cargo.toml has no workspace version line' }
    $current = $match.Groups[1].Value
    if ($current -notmatch $semverPattern) { throw "Current version '$current' is not SemVer" }
    $curParts = [regex]::Match($current, $semverPattern).Groups

    if ($PSCmdlet.ParameterSetName -eq 'Part') {
        $major = [int]$curParts[1].Value
        $minor = [int]$curParts[2].Value
        $patch = [int]$curParts[3].Value
        switch ($Part) {
            'major' { $major++; $minor = 0; $patch = 0 }
            'minor' { $minor++; $patch = 0 }
            'patch' { $patch++ }
        }
        $Version = "$major.$minor.$patch"
    }
    if ($Version -notmatch $semverPattern) { throw "Version '$Version' is not SemVer (expected x.y.z or x.y.z-prerelease)" }
    if ($Version -ceq $current) { throw "Version $Version equals the current version" }

    # 1. Cargo workspace version.
    $newToml = [regex]::Replace($cargoToml, '(?m)^version = "[^"]+"', "version = `"$Version`"", 1)
    [IO.File]::WriteAllText($cargoTomlPath, $newToml, $utf8)
    Write-Host "Cargo.toml: $current -> $Version"

    # 2. Synchronise Cargo.lock through cargo itself.
    Run-Step 'Sync Cargo.lock' { & $Cargo check --workspace --quiet }
    $lock = [IO.File]::ReadAllText($cargoLockPath, [Text.Encoding]::UTF8)
    if ($lock -notmatch "(?m)^version = `"$([regex]::Escape($Version))`"") {
        throw "Cargo.lock was not updated to $Version"
    }
    Write-Host "Cargo.lock: synced to $Version"

    # 3. CHANGELOG: close the Unreleased section under the new version.
    $changelog = [IO.File]::ReadAllText($changelogPath, [Text.Encoding]::UTF8)
    $nl = if ($changelog.Contains("`r`n")) { "`r`n" } else { "`n" }
    $unreleased = [regex]::Match($changelog, '(?m)^## Unreleased\s*$')
    if (-not $unreleased.Success) {
        throw 'CHANGELOG.md has no "## Unreleased" section to release; add one with the changes for this version'
    }
    $afterHeading = $unreleased.Index + $unreleased.Length
    $next = [regex]::Match($changelog.Substring($afterHeading), '(?m)^## ')
    $sectionEnd = if ($next.Success) { $afterHeading + $next.Index } else { $changelog.Length }
    $entries = $changelog.Substring($afterHeading, $sectionEnd - $afterHeading).Trim()
    if (-not $entries) {
        throw 'CHANGELOG.md "## Unreleased" is empty; write the changes for this version first'
    }
    $before = $changelog.Substring(0, $unreleased.Index)
    $after = $changelog.Substring($afterHeading)
    $replacement = "## Unreleased$nl$nl## $Version$nl"
    $newChangelog = $before + $replacement + $after
    [IO.File]::WriteAllText($changelogPath, $newChangelog, $utf8)
    Write-Host "CHANGELOG.md: Unreleased -> ## $Version"

    # 4. Verification suite (can be skipped for a dry run).
    if (-not $SkipChecks) {
        $env:PYTHONIOENCODING = 'utf-8'
        Run-Step 'UI typecheck' { & $Npm run typecheck:ui }
        Run-Step 'UI build' { & $Npm run build:ui }
        Run-Step 'UI browser tests' { & node scripts/run-settings-ui-tests.mjs }
        Run-Step 'Rust format' { & $Cargo fmt --all -- --check }
        Run-Step 'Rust clippy' { & $Cargo clippy --workspace --all-targets -- -D warnings }
        Run-Step 'Rust tests' { & $Cargo test --workspace }
        Run-Step 'Locales' { & $Python scripts/check-locales.py }
        Run-Step 'Settings palette contrast' { & $Python scripts/check-settings-ui-contrast.py }
    } else {
        Write-Host 'Skipping verification suite (-SkipChecks).'
    }

    Write-Host ''
    Write-Host "Prepared v$Version. Next steps:"
    Write-Host "  git add Cargo.toml Cargo.lock CHANGELOG.md"
    Write-Host "  git commit -m `"release: v$Version`""
    Write-Host "  git tag -a v$Version -m `"Nodra v$Version`""
    Write-Host "  git push origin main"
    Write-Host "  git push origin v$Version"
    Write-Host 'Pushing the tag starts the Release workflow (build, optional signing, GitHub Release).'
} finally {
    Pop-Location
}
