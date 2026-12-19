# build_installer.ps1 - Builds Nexora and packs the All-In-One Installer
param(
    [switch]$SkipAppBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

if (-not $SkipAppBuild) {
    Write-Host "[1/4] Building Nexora release binary..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$version = (Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
$installerVersion = (Select-String -Path "installer\Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
if ($installerVersion -ne $version) { throw "Installer and browser versions must match." }

Write-Host "[1b/4] Building PE resource stamper..." -ForegroundColor Cyan
cargo build --release --manifest-path "installer\Cargo.toml" --bin stamp_pe
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$stamper = Join-Path $root "installer\target\release\stamp_pe.exe"

& $stamper "target\release\Nexora.exe" "assets\branding\icon.ico" "assets\manifest\nexora.manifest" $version "Nexora Browser" "Nexora.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[2/4] Staging All-In-One runtime payload for v$version..." -ForegroundColor Cyan

$stage = Join-Path $root "installer\_stage"
$zipPath = Join-Path $root "installer\payload.zip"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item $zipPath -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null

Copy-Item "target\release\Nexora.exe" (Join-Path $stage "Nexora.exe")
if (Test-Path "target\release\WebView2Loader.dll") {
    Copy-Item "target\release\WebView2Loader.dll" (Join-Path $stage "WebView2Loader.dll")
} elseif (Test-Path "assets\dll\x64\WebView2Loader.dll") {
    Copy-Item "assets\dll\x64\WebView2Loader.dll" (Join-Path $stage "WebView2Loader.dll")
}

foreach ($doc in @("README.md", "LICENSE", "CHANGELOG.md")) {
    if (Test-Path $doc) {
        Copy-Item $doc (Join-Path $stage $doc)
    }
}

New-Item -ItemType Directory -Force (Join-Path $stage "assets\branding") | Out-Null
Copy-Item "assets\branding\*" (Join-Path $stage "assets\branding") -Recurse -Force

New-Item -ItemType Directory -Force (Join-Path $stage "runtimes\ultralight") | Out-Null
Copy-Item "runtimes\ultralight\*" (Join-Path $stage "runtimes\ultralight") -Recurse -Force

New-Item -ItemType Directory -Force (Join-Path $stage "runtimes\servo") | Out-Null
Copy-Item "runtimes\servo\*" (Join-Path $stage "runtimes\servo") -Recurse -Force

Write-Host "[3/4] Compressing payload.zip..." -ForegroundColor Cyan
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $stage,
    $zipPath,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false
)
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
$zipMb = [math]::Round((Get-Item $zipPath).Length / 1MB, 2)
Write-Host "Compressed payload.zip: $zipMb MB" -ForegroundColor Green

Write-Host "[4/4] Building NexoraSetup-v$version.exe..." -ForegroundColor Cyan
cargo build --release --manifest-path "installer\Cargo.toml" --bin NexoraSetup
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

New-Item -ItemType Directory -Force "dist" | Out-Null
$setupOut = Join-Path $root "dist\Nexora-Setup-v$version.exe"
$setupBinary = Join-Path $root "installer\target\release\NexoraSetup.exe"
& $stamper $setupBinary "assets\branding\icon.ico" "assets\manifest\nexora.manifest" $version "Nexora Browser Setup v$version" "Nexora-Setup-v$version.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Copy-Item $setupBinary $setupOut -Force
Copy-Item "target\release\Nexora.exe" (Join-Path $root "dist\Nexora.exe") -Force

$setupMb = [math]::Round((Get-Item $setupOut).Length / 1MB, 2)
Write-Host "Built All-In-One Installer: $setupOut ($setupMb MB)" -ForegroundColor Green
Write-Host "Built Auto-Updater Binary:  $root\dist\Nexora.exe" -ForegroundColor Green
