<#
.SYNOPSIS
    Measures how long the WebView2 settings window takes to become ready, first open and reopen.

.DESCRIPTION
    Runs isolated portable instances of Nodra that open the settings window, close it, and open
    it again through the built-in test script. The app logs (RUST_LOG=pecofence=debug) mark each
    stage of the open:

      creating WebView2 environment -> WebView2 environment ready -> host window created
      -> WebView2 controller ready -> page navigation submitted -> settings: page ready

    The script parses those timestamps and writes one CSV row per open:
      run, open (1 = first, 2 = reopen), env_ready_ms, window_ms, controller_ms, navigation_ms,
      page_ready_ms, total_open_ms

    A same-machine comparison only: the first run for a fresh PECOFENCE_INSTANCE has a cold
    WebView2 profile, later runs reuse that profile (the warm profile is what users normally hit).
    Waits are bounded; the measured instance always exits by itself or is killed.
#>
[CmdletBinding()]
param(
    [int]$Runs = 3,
    [string]$Exe = '',
    [string]$OutDir = '',
    [string]$InstancePrefix = 'openperf'
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($OutDir)) { $OutDir = Join-Path $repoRoot '.cache/perf' }
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir -Force | Out-Null }
if ([string]::IsNullOrWhiteSpace($Exe)) { $Exe = Join-Path $repoRoot 'target/release/pecofence.exe' }
$Exe = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Exe)
if (-not (Test-Path $Exe)) { throw "executable not found: $Exe (build it first)" }

$exeDir = Split-Path -Parent $Exe
$cfgFile = Join-Path $exeDir 'config/config.json'
if (-not (Test-Path $cfgFile)) {
    Write-Output 'portable config missing; running a 3 s warm-up instance first...'
    $saved = $env:PECOFENCE_INSTANCE
    $env:PECOFENCE_INSTANCE = "$InstancePrefix" + 'warm'
    try {
        $warm = Start-Process -FilePath $Exe -ArgumentList @('--portable', '--no-hide-icons', '--exit-after', '3000') -PassThru
        if (-not $warm.WaitForExit(20000)) {
            Stop-Process -Id $warm.Id -Force -ErrorAction SilentlyContinue
        }
    }
    finally {
        if ($null -eq $saved) { Remove-Item Env:\PECOFENCE_INSTANCE -ErrorAction SilentlyContinue }
        else { $env:PECOFENCE_INSTANCE = $saved }
    }
}

$logDir = Join-Path $env:LOCALAPPDATA 'PecoFence'
if (-not (Test-Path $logDir)) { New-Item -ItemType Directory -Path $logDir -Force | Out-Null }

# The script opens settings, closes it, and opens it again; the app exits on its own.
$scriptFile = Join-Path $OutDir 'settings-open-script.txt'
@(
    'sleep 900',
    'open-settings',
    'sleep 2500',
    'close-settings',
    'sleep 700',
    'open-settings',
    'sleep 2500',
    'exit'
) | Set-Content -LiteralPath $scriptFile -Encoding ASCII

function Stamp-DeltaMs([string]$from, [string]$to) {
    $a = [DateTimeOffset]::Parse($from, [Globalization.CultureInfo]::InvariantCulture)
    $b = [DateTimeOffset]::Parse($to, [Globalization.CultureInfo]::InvariantCulture)
    return [math]::Round(($b - $a).TotalMilliseconds, 1)
}

function Find-Line([string[]]$lines, [string]$pattern, [int]$start) {
    for ($i = $start; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -match $pattern) { return $i }
    }
    return -1
}

$rows = @()
for ($run = 1; $run -le $Runs; $run++) {
    $instance = "$InstancePrefix$run"
    $logFile = Join-Path $logDir ("pecofence.{0}.log" -f $instance)
    foreach ($suffix in @('', '.prev', '.share', '.share.prev')) {
        $stale = Join-Path $logDir ("pecofence.{0}{1}.log" -f $instance, $suffix)
        Remove-Item -LiteralPath $stale -Force -ErrorAction SilentlyContinue
    }
    $savedInstance = $env:PECOFENCE_INSTANCE
    $savedRustLog = $env:RUST_LOG
    $env:PECOFENCE_INSTANCE = $instance
    $env:RUST_LOG = 'pecofence=debug'
    try {
        # Start-Process joins the array with spaces: quote the path because the repo may hold
        # spaces (D:\nodra\PecoFence-src (2)\...).
        $quotedScript = '"' + $scriptFile + '"'
        $proc = Start-Process -FilePath $Exe -ArgumentList @(
            '--portable', '--no-hide-icons', '--test-script', $quotedScript, '--exit-after', '12000'
        ) -PassThru
    }
    finally {
        if ($null -eq $savedInstance) { Remove-Item Env:\PECOFENCE_INSTANCE -ErrorAction SilentlyContinue }
        else { $env:PECOFENCE_INSTANCE = $savedInstance }
        if ($null -eq $savedRustLog) { Remove-Item Env:\RUST_LOG -ErrorAction SilentlyContinue }
        else { $env:RUST_LOG = $savedRustLog }
    }
    if (-not $proc.WaitForExit(20000)) {
        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        Write-Warning "run $run did not exit in 20 s; killed"
    }
    Start-Sleep -Milliseconds 150
    if (-not (Test-Path $logFile)) { Write-Warning "run ${run}: log missing"; continue }
    $lines = Get-Content -LiteralPath $logFile -ErrorAction SilentlyContinue
    $cursor = 0
    for ($open = 1; $open -le 2; $open++) {
        $iCreate = Find-Line $lines 'settings: creating WebView2 environment' $cursor
        $iEnv = Find-Line $lines 'settings: WebView2 environment ready' $cursor
        $iHost = Find-Line $lines 'settings: host window created' $cursor
        $iController = Find-Line $lines 'settings: WebView2 controller ready' $cursor
        $iNav = Find-Line $lines 'settings: page navigation submitted' $cursor
        $iReady = Find-Line $lines 'settings: page ready' $cursor
        if ($open -eq 2 -and $iCreate -lt 0) { $iCreate = $iHost }
        if ($iCreate -lt 0 -or $iHost -lt 0 -or $iController -lt 0 -or $iNav -lt 0 -or $iReady -lt 0) {
            Write-Warning "run ${run} open ${open}: missing stage lines"
            break
        }
        $times = @{}
        foreach ($entry in @(
            @('create', $iCreate), @('env', $iEnv), @('host', $iHost),
            @('controller', $iController), @('nav', $iNav), @('ready', $iReady)
        )) {
            if ($entry[1] -ge 0 -and $lines[$entry[1]] -match '^(\S+)') { $times[$entry[0]] = $Matches[1] }
        }
        $base = if ($times.ContainsKey('create') -and $times['create'] -and $open -eq 1) { $times['create'] } else { $times['host'] }
        $rows += [pscustomobject]@{
            run           = $run
            open          = $open
            env_ready_ms  = if ($times.ContainsKey('env')) { Stamp-DeltaMs $base $times['env'] } else { $null }
            window_ms     = Stamp-DeltaMs $base $times['host']
            controller_ms = if ($times.ContainsKey('controller')) { Stamp-DeltaMs $times['host'] $times['controller'] } else { $null }
            navigation_ms = if ($times.ContainsKey('nav')) { Stamp-DeltaMs $times['controller'] $times['nav'] } else { $null }
            page_ready_ms = Stamp-DeltaMs $times['nav'] $times['ready']
            total_open_ms = Stamp-DeltaMs $base $times['ready']
        }
        $cursor = $iReady + 1
    }
}

if ($rows.Count -eq 0) { throw 'no settings-open measurements were captured' }
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$csv = Join-Path $OutDir ("settings-open-{0}.csv" -f $stamp)
$rows | Export-Csv -LiteralPath $csv -NoTypeInformation -Encoding UTF8
$rows | Format-Table -AutoSize
Write-Output ("csv: {0}" -f $csv)
