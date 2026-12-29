<#
.SYNOPSIS
    Performance regression baseline for Nodra (PecoFence) - startup + idle resource cost.

.DESCRIPTION
    Runs N isolated app instances (one per run, own PECOFENCE_INSTANCE and log file) and
    records, per run:

      * startup stages from the log  (total_ms, windows_first_draw_ms)
      * startup memory line from the log (printed for reference, not turned into CSV columns)
      * worst `animation run stuttered` max_frame_ms from the log
      * idle CPU %, measured by sampling TotalProcessorTime once per second and normalising
        by the number of logical cores
      * WorkingSet64 / PrivateMemorySize64 / HandleCount / Threads.Count (median of samples)

    Results go to a CSV in -OutDir and a median summary on the console.

    Every wait in this script has a wall-clock bound; it can never hang and never leaves an
    orphan process behind (each run either exits by itself via --exit-after or is killed after
    a bounded wait). It is idempotent: stale per-instance logs are removed before each run and
    the portable seed config is only created when missing.

.PARAMETER Runs
    Number of measured runs. Default 3.

.PARAMETER IdleSeconds
    Seconds of idle sampling per run. Default 20.

.PARAMETER Exe
    The release executable to measure.
    Default: <repo root>/target/release/pecofence.exe, where <repo root> is the parent of this
    script's directory. (Kept as an ASCII-only default on purpose: Windows PowerShell 5.1
    reads BOM-less .ps1 files as ANSI, so a non-ASCII literal here would arrive mangled.)

.PARAMETER OutDir
    Directory for the CSV. Default <repo>/.cache/perf

.PARAMETER InstancePrefix
    PECOFENCE_INSTANCE prefix; run i uses "<prefix>i" (perf1, perf2, ...). Default "perf".
    Warm-up (if needed) uses "<prefix>0".

.PARAMETER StartupGraceSeconds
    Seconds to let startup finish before idle sampling starts. Default 5.
    Use 70 for a steady-state idle number: the app polls its monitor set at 2 Hz for the first
    60 s (DISPLAY_BOOT_MS), so shorter grace values measure "booting idle".

.PARAMETER SeedConfig
    Optional directory holding a config.json (with fences and items) copied into the portable
    config dir before the first run, so every run measures the same item set.
    Default: D:/pfbench/config when it exists.

.PARAMETER NoWarmup
    Skip the untimed warm-up that populates the portable config dir when it is still empty.
    Without a warm-up, run 1 may include first-run work and is not comparable with the others.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/perf-baseline.ps1 -Runs 3

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/perf-baseline.ps1 -Runs 1 -IdleSeconds 8
#>
[CmdletBinding()]
param(
    [int]$Runs = 3,
    [int]$IdleSeconds = 20,
    [string]$Exe = '',
    [string]$OutDir = '',
    [string]$InstancePrefix = 'perf',
    [int]$StartupGraceSeconds = 5,
    [string]$SeedConfig = 'D:/pfbench/config',
    [switch]$NoWarmup
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($Runs -lt 1) { throw "-Runs must be >= 1 (got $Runs)" }
if ($IdleSeconds -lt 1) { throw "-IdleSeconds must be >= 1 (got $IdleSeconds)" }
if ($StartupGraceSeconds -lt 1) { throw "-StartupGraceSeconds must be >= 1" }

# ---------------------------------------------------------------- paths / environment
$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($OutDir)) { $OutDir = Join-Path $repoRoot '.cache/perf' }
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir -Force | Out-Null }

if ([string]::IsNullOrWhiteSpace($Exe)) { $Exe = Join-Path $repoRoot 'target/release/pecofence.exe' }
$Exe = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Exe)
if (-not (Test-Path $Exe)) { throw "executable not found: $Exe (build it with: cargo build --release)" }
$exeDir = Split-Path -Parent $Exe

$logDir = Join-Path $env:LOCALAPPDATA 'PecoFence'
if (-not (Test-Path $logDir)) { New-Item -ItemType Directory -Path $logDir -Force | Out-Null }

$cores = [Environment]::ProcessorCount
$winver = [System.Environment]::OSVersion.Version.ToString()

# ---------------------------------------------------------------- WebView2Loader.dll
# The WebView2 host needs WebView2Loader.dll beside the exe; a plain `cargo build --release`
# on an MSVC toolchain leaves it in the cargo target dir, so copy it in when it is missing.
$loader = Join-Path $exeDir 'WebView2Loader.dll'
if (-not (Test-Path $loader)) {
    $candidates = @(
        (Join-Path $exeDir 'WebView2Loader.dll'),
        (Join-Path $repoRoot 'target/x86_64-pc-windows-gnu/release/WebView2Loader.dll'),
        (Join-Path $repoRoot 'target/release/WebView2Loader.dll'),
        (Join-Path $repoRoot 'target/debug/WebView2Loader.dll'),
        (Join-Path $repoRoot 'vendor/microsoft-webview2/WebView2Loader.dll')
    )
    $source = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $source) {
        throw "WebView2Loader.dll is not next to $Exe and no copy was found in target/. Build or package the app first."
    }
    Copy-Item -LiteralPath $source -Destination $loader -Force
    Write-Output "copied WebView2Loader.dll from $source"
}

# ---------------------------------------------------------------- portable config seed
# `--portable` keeps configuration next to the exe (<exe dir>\config). Seeding it makes runs
# comparable: same fences, same items, same icon set on every run.
$cfgDir = Join-Path $exeDir 'config'
$cfgFile = Join-Path $cfgDir 'config.json'
if (-not [string]::IsNullOrWhiteSpace($SeedConfig) -and (Test-Path $SeedConfig)) {
    $seedFile = Join-Path $SeedConfig 'config.json'
    if ((Test-Path $seedFile) -and -not (Test-Path $cfgFile)) {
        if (-not (Test-Path $cfgDir)) { New-Item -ItemType Directory -Path $cfgDir -Force | Out-Null }
        Copy-Item -LiteralPath $seedFile -Destination $cfgFile -Force
        $seedThemes = Join-Path $SeedConfig 'themes'
        if (Test-Path $seedThemes) {
            Copy-Item -LiteralPath $seedThemes -Destination $cfgDir -Recurse -Force
        }
        Write-Output "seeded portable config from $seedFile"
    }
}

# ---------------------------------------------------------------- helpers
function Get-Median {
    param([double[]]$Values)
    if ($null -eq $Values -or $Values.Count -eq 0) { return $null }
    $sorted = @($Values | Sort-Object)
    $n = $sorted.Count
    if ($n % 2 -eq 1) { return [double]$sorted[[int](($n - 1) / 2)] }
    return ([double]$sorted[$n / 2 - 1] + [double]$sorted[$n / 2]) / 2.0
}

function Wait-Until {
    # Bounded wait: returns when the wall clock passes $Deadline (never loops forever).
    param([datetime]$Deadline, [int]$StepMs = 100)
    while ([datetime]::UtcNow -lt $Deadline) {
        Start-Sleep -Milliseconds $StepMs
    }
}

function Wait-ProcessExit {
    param($Process, [int]$TimeoutSeconds)
    try {
        Wait-Process -Id $Process.Id -Timeout $TimeoutSeconds -ErrorAction Stop
        return $true
    }
    catch {
        return $false
    }
}

function Read-LogText {
    param([string]$Path)
    for ($try = 0; $try -lt 10; $try++) {
        try {
            if (-not (Test-Path $Path)) { return $null }
            return [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
        }
        catch {
            Start-Sleep -Milliseconds 200
        }
    }
    return $null
}

function Start-MeasuredRun {
    param(
        [string]$Instance,
        [int]$ExitAfterMs,
        [switch]$Unmeasured
    )
    # Remove this instance's logs so the parse only ever sees this run.
    foreach ($suffix in @('', '.prev', '.share', '.share.prev')) {
        $stale = Join-Path $logDir ("pecofence.{0}{1}.log" -f $Instance, $suffix)
        if (Test-Path $stale) { Remove-Item -LiteralPath $stale -Force -ErrorAction SilentlyContinue }
    }

    $savedInstance = $env:PECOFENCE_INSTANCE
    $savedPerf = $env:PECOFENCE_PERF
    $env:PECOFENCE_INSTANCE = $Instance
    $env:PECOFENCE_PERF = '1'
    try {
        $args = @('--portable', '--no-hide-icons', '--dump-stats', '--exit-after', "$ExitAfterMs")
        $proc = Start-Process -FilePath $Exe -ArgumentList $args -PassThru
    }
    finally {
        # The child inherited the environment; keep this shell clean for the next run.
        if ($null -eq $savedInstance) { Remove-Item Env:\PECOFENCE_INSTANCE -ErrorAction SilentlyContinue }
        else { $env:PECOFENCE_INSTANCE = $savedInstance }
        if ($null -eq $savedPerf) { Remove-Item Env:\PECOFENCE_PERF -ErrorAction SilentlyContinue }
        else { $env:PECOFENCE_PERF = $savedPerf }
    }
    return $proc
}

# ---------------------------------------------------------------- warm-up (untimed)
if (-not $NoWarmup -and -not (Test-Path $cfgFile)) {
    $warmInstance = "$InstancePrefix" + '0'
    Write-Output "warm-up: populating portable config ($cfgFile) with instance '$warmInstance' ..."
    $warm = Start-MeasuredRun -Instance $warmInstance -ExitAfterMs 4000 -Unmeasured
    if (-not (Wait-ProcessExit -Process $warm -TimeoutSeconds 30)) {
        Stop-Process -Id $warm.Id -Force -ErrorAction SilentlyContinue
        Write-Warning "warm-up instance did not exit by itself; killed after 30 s"
    }
    Write-Output "warm-up finished (config.json present: $(Test-Path $cfgFile))"
}

# ---------------------------------------------------------------- measured runs
$rows = @()
$notes = @()

# The app polls the monitor set at 2 Hz (MONITOR_POLL_MS = 500 in crates/app/src/app/mod.rs)
# for the first DISPLAY_BOOT_MS = 60 s of its life, then stops. An idle window that starts
# before that point measures "booting idle", not steady-state idle: record which one this was.
if (($StartupGraceSeconds + $IdleSeconds) -lt 60) {
    $notes += "idle window sits inside the 60 s display-boot window (2 Hz monitor polling); " +
              "use -StartupGraceSeconds 70 for steady-state idle"
}
$header = 'run,startup_total_ms,windows_first_draw_ms,idle_cpu_pct,ws_mb,private_mb,handles,threads,max_frame_ms'

for ($i = 1; $i -le $Runs; $i++) {
    $instance = "$InstancePrefix$i"
    # 6 s of headroom over the sampling window: startup grace + idle window + shutdown.
    $exitAfterMs = ($StartupGraceSeconds + $IdleSeconds + 6) * 1000
    $logFile = Join-Path $logDir ("pecofence.{0}.log" -f $instance)

    Write-Output ("run {0}/{1}: instance={2} log={3}" -f $i, $Runs, $instance, $logFile)
    $proc = Start-MeasuredRun -Instance $instance -ExitAfterMs $exitAfterMs

    $earlyExit = $false
    Wait-Until -Deadline ([datetime]::UtcNow.AddSeconds($StartupGraceSeconds)) -StepMs 100

    if ($proc.HasExited) {
        $earlyExit = $true
        $notes += "run $i exited during startup (code $($proc.ExitCode)) - no idle sample"
    }

    $cpuStartMs = 0.0
    $ws = @(); $priv = @(); $handles = @(); $threads = @()
    $elapsedSeconds = 0.0
    if (-not $earlyExit) {
        try { $proc.Refresh(); $cpuStartMs = $proc.TotalProcessorTime.TotalMilliseconds }
        catch { $earlyExit = $true; $notes += "run ${i}: cannot read processor time ($($_.Exception.Message))" }
    }
    if (-not $earlyExit) {
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        for ($s = 1; $s -le $IdleSeconds; $s++) {
            Start-Sleep -Milliseconds 1000
            if ($proc.HasExited) { $notes += "run $i exited while sampling at ${s}s"; break }
            try {
                $proc.Refresh()
                $ws += [double]$proc.WorkingSet64 / 1MB
                $priv += [double]$proc.PrivateMemorySize64 / 1MB
                $handles += [double]$proc.HandleCount
                $threads += [double]$proc.Threads.Count
            }
            catch { $notes += "run ${i}: sampling failed at ${s}s ($($_.Exception.Message))"; break }
        }
        $sw.Stop()
        $elapsedSeconds = $sw.Elapsed.TotalSeconds
    }

    $cpuDeltaMs = 0.0
    $idleCpu = $null
    if (-not $earlyExit -and $elapsedSeconds -gt 0) {
        try {
            $proc.Refresh()
            $cpuDeltaMs = $proc.TotalProcessorTime.TotalMilliseconds - $cpuStartMs
            if ($elapsedSeconds -gt 0) {
                $idleCpu = [math]::Round(($cpuDeltaMs / ($elapsedSeconds * 1000.0 * $cores)) * 100.0, 3)
            }
        }
        catch { $notes += "run ${i}: final processor-time read failed" }
    }

    # Terminate: normally --exit-after has already done it; never leave an orphan.
    if (-not $proc.HasExited) {
        $graceSeconds = [int][math]::Ceiling($exitAfterMs / 1000.0) + 10
        if (-not (Wait-ProcessExit -Process $proc -TimeoutSeconds $graceSeconds)) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            $notes += "run $i did not honour --exit-after; force-stopped"
        }
    }

    # ---------------------------------------------------------------- log parse
    $text = Read-LogText -Path $logFile
    $startupTotal = $null
    $firstDraw = $null
    $maxFrame = $null
    $memLine = $null
    $fenceCount = $null
    if ($null -eq $text) {
        $notes += "run ${i}: log file missing ($logFile) - instance did not start?"
    }
    else {
        $m = [regex]::Match($text, 'startup stages total_ms=([0-9.]+) stages=(.*)')
        if ($m.Success) {
            $startupTotal = [double]$m.Groups[1].Value
            $d = [regex]::Match($m.Groups[2].Value, 'windows_first_draw=([0-9.]+)ms')
            if ($d.Success) { $firstDraw = [double]$d.Groups[1].Value }
        }
        else {
            $notes += "run ${i}: no 'startup stages' line (PECOFENCE_PERF not seen by the app?)"
        }
        $mf = [regex]::Match($text, 'startup memory memory=(.+)')
        if ($mf.Success) { $memLine = $mf.Groups[1].Value.Trim() }
        $frames = [regex]::Matches($text, 'animation run stuttered .*?max_frame_ms=([0-9.]+)')
        foreach ($f in $frames) {
            $v = [double]$f.Groups[1].Value
            if ($null -eq $maxFrame -or $v -gt $maxFrame) { $maxFrame = $v }
        }
        $fc = [regex]::Match($text, 'config loaded .*fences=(\d+)')
        if ($fc.Success) { $fenceCount = [int]$fc.Groups[1].Value }
    }

    $wsMedian = Get-Median -Values $ws
    $privMedian = Get-Median -Values $priv
    $handleMedian = Get-Median -Values $handles
    $threadMedian = Get-Median -Values $threads

    $row = [ordered]@{
        run                  = $i
        startup_total_ms     = $(if ($null -eq $startupTotal) { '' } else { [math]::Round($startupTotal, 1) })
        windows_first_draw_ms = $(if ($null -eq $firstDraw) { '' } else { [math]::Round($firstDraw, 1) })
        idle_cpu_pct         = $(if ($null -eq $idleCpu) { '' } else { $idleCpu })
        ws_mb                = $(if ($null -eq $wsMedian) { '' } else { [math]::Round($wsMedian, 1) })
        private_mb           = $(if ($null -eq $privMedian) { '' } else { [math]::Round($privMedian, 1) })
        handles              = $(if ($null -eq $handleMedian) { '' } else { [int]$handleMedian })
        threads              = $(if ($null -eq $threadMedian) { '' } else { [int]$threadMedian })
        max_frame_ms         = $(if ($null -eq $maxFrame) { '' } else { [math]::Round($maxFrame, 1) })
    }
    $rows += [pscustomobject]$row

    Write-Output ("  startup={0} ms (first draw {1} ms)  idle_cpu={2}%  ws={3} MB  private={4} MB  handles={5}  threads={6}  max_frame={7} ms  fences={8}" -f `
            $row.startup_total_ms, $row.windows_first_draw_ms, $row.idle_cpu_pct, $row.ws_mb, `
            $row.private_mb, $row.handles, $row.threads, `
        $(if ($null -eq $maxFrame) { 'n/a' } else { $maxFrame }), $fenceCount)
    if ($memLine) { Write-Output "  startup memory: $memLine" }
}

# ---------------------------------------------------------------- CSV
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$csvLatest = Join-Path $OutDir 'perf-baseline.csv'
$csvStamped = Join-Path $OutDir ("perf-baseline-{0}.csv" -f $stamp)

$csvText = New-Object System.Collections.Generic.List[string]
$csvText.Add($header)
foreach ($r in $rows) {
    $csvText.Add(('{0},{1},{2},{3},{4},{5},{6},{7},{8}' -f `
                $r.run, $r.startup_total_ms, $r.windows_first_draw_ms, $r.idle_cpu_pct, `
                $r.ws_mb, $r.private_mb, $r.handles, $r.threads, $r.max_frame_ms))
}
[System.IO.File]::WriteAllLines($csvLatest, $csvText, (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllLines($csvStamped, $csvText, (New-Object System.Text.UTF8Encoding($false)))

# ---------------------------------------------------------------- summary (medians)
function Get-ColumnValues {
    param($Rows, [string]$Name)
    $values = @()
    foreach ($r in $Rows) {
        $v = $r.$Name
        if ($null -ne $v -and "$v" -ne '') { $values += [double]$v }
    }
    return [double[]]$values
}

$summaryKeys = @('startup_total_ms', 'windows_first_draw_ms', 'idle_cpu_pct', 'ws_mb', 'private_mb', 'handles', 'threads', 'max_frame_ms')
$summary = [ordered]@{}
foreach ($k in $summaryKeys) {
    $vals = Get-ColumnValues -Rows $rows -Name $k
    $summary[$k] = Get-Median -Values $vals
}

# Fixed-width rendering on purpose: Format-Table interleaves badly with redirected output
# and wraps the last column, which made copy-pasted baselines unreadable.
$fmt = '{0,3} {1,9} {2,9} {3,9} {4,7} {5,7} {6,7} {7,7} {8,9}'
$report = New-Object System.Collections.Generic.List[string]
$report.Add('')
$report.Add('=== runs ==================================================================================')
$report.Add(($fmt -f 'run', 'startup_ms', 'firstdraw_ms', 'idle_cpu%', 'ws_mb', 'priv_mb', 'handles', 'threads', 'maxframe_ms'))
$report.Add(($fmt -f '---', '----------', '------------', '---------', '------', '-------', '-------', '-------', '-----------'))
foreach ($r in $rows) {
    $mf = $(if ("$($r.max_frame_ms)" -eq '') { 'n/a' } else { $r.max_frame_ms })
    $report.Add(($fmt -f `
                $r.run, $r.startup_total_ms, $r.windows_first_draw_ms, $r.idle_cpu_pct, `
                $r.ws_mb, $r.private_mb, $r.handles, $r.threads, $mf))
}
$report.Add('')
$report.Add('=== median over measured runs =============================================================')
foreach ($k in $summaryKeys) {
    $v = $summary[$k]
    if ($null -eq $v) { $report.Add(("  {0,-22} n/a" -f $k)) }
    else { $report.Add(("  {0,-22} {1}" -f $k, [math]::Round([double]$v, 3))) }
}
$report.Add(("  {0,-22} {1}" -f 'logical_cores', $cores))
$report.Add(("  {0,-22} {1}" -f 'windows', $winver))
$report.Add(("  {0,-22} {1}" -f 'runs', "$Runs (idle window ${IdleSeconds}s, grace ${StartupGraceSeconds}s)"))
$report.Add('')
$report.Add("csv: $csvLatest")
$report.Add("csv: $csvStamped")

if ($notes.Count -gt 0) {
    $report.Add('')
    $report.Add('=== notes ===============================================================')
    foreach ($n in $notes) { $report.Add("  - $n") }
}
Write-Output ''
# One pipeline object per line: everything stays in a single output stream, so redirecting or
# piping the script keeps the report's line breaks intact.
foreach ($line in $report) { Write-Output $line }

# A run without a startup-stages line is not a usable baseline: fail loudly instead of
# reporting an empty median that looks like a good result.
$usable = @($rows | Where-Object { "$($_.startup_total_ms)" -ne '' }).Count
if ($usable -eq 0) {
    Write-Error "no usable run: no 'startup stages' line in any instance log (looked in $logDir)"
    exit 1
}
if ($usable -lt $Runs) {
    Write-Warning "only $usable of $Runs runs produced a startup measurement"
    exit 1
}
exit 0
