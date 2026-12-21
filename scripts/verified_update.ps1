# Run only after an explicit update request from Nexora Settings.
$ErrorActionPreference = 'Stop'
$running = Get-Process -Id ([int]$env:NEXORA_PARENT)
$exe = $running.Path
$folder = Split-Path -LiteralPath $exe
$version = $env:NEXORA_VERSION
$sha = $env:NEXORA_SHA256
if ((Split-Path -Leaf $exe) -ne 'Nexora.exe' -or $version -notmatch '^\d+\.\d+\.\d+$' -or $sha -notmatch '^[0-9a-f]{64}$') { throw 'Invalid release metadata' }
$publisher = Get-AuthenticodeSignature -LiteralPath $exe
if ($publisher.Status -ne 'Valid') { throw 'The installed browser is unsigned. Use manual setup.' }
function Assert-NexoraBinary([string]$path) {
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    if ($hash -ne $sha) { throw 'Release checksum mismatch' }
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    if ($signature.Status -ne 'Valid' -or $publisher.SignerCertificate.Thumbprint -ne $signature.SignerCertificate.Thumbprint) { throw 'Publisher mismatch' }
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($path)
    if ($info.OriginalFilename -ne 'Nexora.exe' -or $info.ProductName -ne 'Nexora' -or $info.FileVersion -ne $version) { throw 'Unexpected binary identity' }
}
$staged = Join-Path $folder ("Nexora-" + [guid]::NewGuid().ToString('N') + '.exe')
$backup = Join-Path $folder 'Nexora.previous.bak'
try {
    Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/aksh120/Nexora/releases/download/v$version/Nexora.exe" -OutFile $staged -TimeoutSec 180
    Assert-NexoraBinary $staged
    if (!$running.CloseMainWindow() -or !$running.WaitForExit(30000)) { throw 'Browser is still in use' }
    [IO.File]::Replace($staged, $exe, $backup)
    try {
        Assert-NexoraBinary $exe
        $next = Start-Process -FilePath $exe -WorkingDirectory $folder -ArgumentList '--updated' -PassThru
        if ($next.WaitForExit(10000)) { throw 'New build closed at startup' }
    } catch {
        [IO.File]::Replace($backup, $exe, $staged)
        Start-Process -FilePath $exe -WorkingDirectory $folder
        throw
    }
} finally {
    if (Test-Path -LiteralPath $staged) { Remove-Item -LiteralPath $staged -Force }
}
