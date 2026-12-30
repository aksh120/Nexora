# Run manually during final validation on a Windows desktop.
$ErrorActionPreference = 'Stop'
$previous = $env:NEXORA_TEST_ENGINE
$settled = $env:NEXORA_MEASURE_SETTLED
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    $env:NEXORA_MEASURE_SETTLED = '1'
    $results = foreach ($mode in 'Standard','Ultralight','Servo') {
        $env:NEXORA_TEST_ENGINE = $mode.ToLowerInvariant()
        cargo test --locked --offline -j 1 engine_workloads -- --ignored --nocapture --test-threads=1 | Out-Host
        if ($LASTEXITCODE) { throw "Incomplete benchmark for $mode" }
        Get-Content "target/bench-$mode.json" -Raw | ConvertFrom-Json
    }
    $results | ConvertTo-Json -Depth 40 | Set-Content target/phase1-benchmarks.json -Encoding UTF8
} finally {
    $env:NEXORA_TEST_ENGINE = $previous
    $env:NEXORA_MEASURE_SETTLED = $settled
    Pop-Location
}
