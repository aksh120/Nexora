param([string]$Binary = "$PSScriptRoot/../target/release/Nexora.exe")
# Simulate network, signing and process boundaries. Run the actual hash,
# PE identity check, replacement and rollback in a disposable directory.
$ErrorActionPreference = 'Stop'
$Binary = (Resolve-Path $Binary).Path
$dir = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid()))
$installed = Join-Path $dir.FullName 'Nexora.exe'
$original = @($env:NEXORA_PARENT,$env:NEXORA_VERSION,$env:NEXORA_SHA256)
function Get-Process($Id) {
    $mock = [pscustomobject]@{Path=$installed}
    $mock | Add-Member ScriptMethod CloseMainWindow { $true }
    $mock | Add-Member ScriptMethod WaitForExit { $true }
    return $mock
}
function Get-AuthenticodeSignature($LiteralPath) {
    $cert = if ($case -eq 'publisher' -and $LiteralPath -ne $installed) {'other'} else {'fixture'}
    return @{Status='Valid';SignerCertificate=@{Thumbprint=$cert}}
}
function Invoke-WebRequest([switch]$UseBasicParsing,$Uri,$OutFile,$TimeoutSec) {
    if ($case -eq 'interrupted') { throw 'Interrupted download' }
    Copy-Item -LiteralPath $Binary -Destination $OutFile
}
function Start-Process($FilePath,$WorkingDirectory,$ArgumentList,[switch]$PassThru) {
    if ($FilePath -ne $installed) { throw 'Unexpected launch path' }
    $calls.Count++
    $mock = [pscustomobject]@{}
    $mock | Add-Member ScriptMethod WaitForExit { $case -eq 'rollback' }
    if ($PassThru) { return $mock }
}
try {
    $env:NEXORA_PARENT = '1'
    $env:NEXORA_VERSION = [Diagnostics.FileVersionInfo]::GetVersionInfo($Binary).FileVersion
    $digest = (Get-FileHash $Binary).Hash
    $cases = [ordered]@{interrupted='Interrupted download';checksum='Release checksum mismatch';publisher='Publisher mismatch';rollback='New build closed at startup';success=''}
    foreach ($case in $cases.Keys) {
        $calls = @{Count=0}
        [IO.File]::WriteAllText($installed,'previous')
        $env:NEXORA_SHA256 = if ($case -eq 'checksum') { '0'*64 } else { $digest }
        $msg = ''
        try { & "$PSScriptRoot/verified_update.ps1" } catch { $msg = $_.Exception.Message }
        if ($msg -ne $cases[$case]) { throw "Unexpected result for $case ($msg)" }
        if ($case -eq 'success') {
            if ((Get-FileHash $installed).Hash -ne $digest -or $calls.Count -ne 1 -or [IO.File]::ReadAllText("$dir/Nexora.previous.bak") -ne 'previous') { throw 'Upgrade failed' }
        } elseif ([IO.File]::ReadAllText($installed) -ne 'previous' -or $calls.Count -ne (2 * [int]($case -eq 'rollback'))) { throw "Recovery failed for $case" }
        Write-Output "$case passed"
    }
} finally {
    $env:NEXORA_PARENT,$env:NEXORA_VERSION,$env:NEXORA_SHA256 = $original
    Remove-Item -LiteralPath $dir.FullName -Recurse -Force
}
