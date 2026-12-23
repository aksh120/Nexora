param([ValidateRange(1,100)][int]$Runs=5)
$ErrorActionPreference = 'Stop'
function Get-Median([double[]]$Values) {
    $sorted = @($Values | Sort-Object)
    $middle = [int][math]::Floor($sorted.Count/2)
    if ($sorted.Count % 2) { return $sorted[$middle] }
    return ($sorted[$middle-1]+$sorted[$middle])/2
}
$reports = foreach ($run in 1..$Runs) {
    $data = Get-Content "$PSScriptRoot/../target/run-$run-servo.json" -Raw | ConvertFrom-Json
    $r = $data.reports[0]
    if ($r.engine_mode -ne 'Servo' -or $r.tab_switch_latencies_ms.Count -ne 5 -or
        $null -eq $r.private_commit_mib -or $null -eq $r.idle_cpu_percent -or
        !$r.checks.article_scroll_preserved -or !$r.checks.video_played_and_seeked -or
        !$r.checks.muted_short_remained_silent -or !$r.checks.issues_back_restored_scroll) {
        throw "Incomplete or failed Servo workload $run"
    }
    $r
}
$memory = Get-Median $reports.memory_total_mb
$switch = Get-Median $reports.tab_switch_latencies_ms
$cpu = Get-Median $reports.idle_cpu_percent
[pscustomobject]@{
    Runs = $Runs
    MedianSummedWorkingSetMiB = $memory
    MedianPrivateCommitMiB = Get-Median $reports.private_commit_mib
    MedianSwitchMs = $switch
    StallsOver250ms = @($reports.tab_switch_latencies_ms | Where-Object {$_ -gt 250}).Count
    MedianCpuPercent = $cpu
    WorkingSetTarget = $memory -le 500
    SwitchTarget = $switch -lt 50
    CpuTarget = $cpu -lt 2
}
