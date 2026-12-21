param(
    [ValidateRange(1,100)][int]$Runs = 5,
    [ValidateRange(1,3600)][int]$SoakSeconds = 600,
    [switch]$SkipSoak,
    [switch]$OnlySoak
)
$ErrorActionPreference = 'Stop'
if ($SkipSoak -and $OnlySoak) { throw 'Choose a workload.' }
Push-Location (Split-Path $PSScriptRoot -Parent)
$oldMode = $env:NEXORA_TEST_ENGINE
$oldDuration = $env:NEXORA_SOAK_SECONDS
try {
    $env:NEXORA_SOAK_SECONDS = "$SoakSeconds"
    $failed = @()
    $modes = 'standard','ultralight','servo'
    $tasks = @()
    if (!$OnlySoak) { $tasks += 1..$Runs }
    if (!$SkipSoak) { $tasks += 'soak' }
    foreach ($task in $tasks) {
        foreach ($mode in $modes) {
            $env:NEXORA_TEST_ENGINE = $mode
            $name = if ($task -eq 'soak') { 'sustained_iframe_controls' } else { 'engine_workloads' }
            $prefix = "target/run-$task-$mode"
            Write-Host "Running $mode $task"
            $start = Get-Date
            $ErrorActionPreference = 'Continue'
            cargo test --locked --offline -j 1 $name -- --ignored --nocapture --test-threads=1 *> "$prefix.log"
            $code = $LASTEXITCODE
            $ErrorActionPreference = 'Stop'
            if ($code -ne 0 -or !(Select-String -Quiet -Path "$prefix.log" -Pattern 'test result: ok. 1 passed')) {
                $failed += $prefix
                Get-Content "$prefix.log" -Tail 16
            } elseif ($task -ne 'soak') {
                $report = Get-Item "target/bench-$mode.json"
                if ($report.LastWriteTime -lt $start) { throw "Stale result for $prefix" }
                Copy-Item $report.FullName "$prefix.json"
            }
        }
    }
    if ($failed.Count) { throw "Failed checks in $failed" }
} finally {
    $env:NEXORA_TEST_ENGINE = $oldMode
    $env:NEXORA_SOAK_SECONDS = $oldDuration
    Pop-Location
}
