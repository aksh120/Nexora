param(
    [int]$BrowserPid,
    [ValidateRange(1,120)][int]$Seconds = 10
)
# Sample a running Nexora instance. Keep the GPU counter query outside the browser.
$ErrorActionPreference = 'Stop'
if (!$BrowserPid) {
    $apps = @(Get-Process Nexora)
    if ($apps.Count -ne 1) { throw 'Specify -BrowserPid for one running Nexora instance.' }
    $BrowserPid = $apps[0].Id
}
$root = Get-Process -Id $BrowserPid
if ($root.ProcessName -notmatch '^Nexora(-[0-9a-f]+)?$') { throw 'Expected Nexora.' }
function Get-NexoraTree {
    $children = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId
    $ids = [Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($BrowserPid)
    do {
        $before = $ids.Count
        foreach ($child in $children) {
            if ($ids.Contains($child.ParentProcessId)) { [void]$ids.Add($child.ProcessId) }
        }
    } while ($ids.Count -gt $before)
    Get-Process -Id @($ids) -ErrorAction SilentlyContinue
}
$previous = @{}
$gpu = $true
for ($i=0; $i -le $Seconds; $i++) {
    if ($root.HasExited) { break }
    $tree = @(Get-NexoraTree)
    $current = @{}
    $cpu = 0
    foreach ($proc in $tree) {
        $current[$proc.Id] = $proc.CPU
        if ($previous.ContainsKey($proc.Id)) { $cpu += [math]::Max(0.0, ($proc.CPU - $previous[$proc.Id])) }
    }
    $now = [DateTime]::UtcNow
    if ($i) {
        $peak = $null
        if ($gpu) {
            try {
                $engines = @{}
                foreach ($counter in (Get-Counter '\GPU Engine(*)\Utilization Percentage').CounterSamples) {
                    if ($counter.InstanceName -match '^pid_(\d+)_(.+)$' -and $current.ContainsKey([int]$Matches[1])) {
                        $engines[$Matches[2]] += $counter.CookedValue
                    }
                }
                if ($engines.Count) { $peak = ($engines.Values | Measure-Object -Maximum).Maximum }
            } catch { $gpu = $false; Write-Warning 'GPU counters unavailable' }
        }
        [pscustomobject]@{
            TimeUtc = $now
            Processes = $tree.Count
            PrivateCommitMiB = [math]::Round(($tree | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB,1)
            SummedWorkingSetMiB = [math]::Round(($tree | Measure-Object WorkingSet64 -Sum).Sum / 1MB,1)
            CpuPercent = [math]::Round(100 * $cpu / ($now - $last).TotalSeconds / [Environment]::ProcessorCount,2)
            BusiestGpuEnginePercent = $peak
        }
    }
    $previous = $current
    $last = $now
    if ($i -lt $Seconds) { Start-Sleep -Seconds 1 }
}
