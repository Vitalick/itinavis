#Requires -Version 7.3
<#
.SYNOPSIS
    Start temporary protocol servers, run the Itinavis tests and clean up each server.
.EXAMPLE
    ./testing/docker/Test-Protocols.ps1
.EXAMPLE
    ./testing/docker/Test-Protocols.ps1 -Service S3,OpenSSH
#>
[CmdletBinding()]
param(
    [ValidateSet('S3','OpenSSH','FTP','WebDAV','Telnet','Azure','GCS')]
    [string[]] $Service = @('S3','OpenSSH','FTP','WebDAV','Telnet','Azure','GCS'),
    [string] $Cli
)
$ErrorActionPreference = 'Stop'
if ($Cli) { $Cli = (Resolve-Path -LiteralPath $Cli).Path }
$os = & docker version --format '{{.Server.Os}}'
if ($LASTEXITCODE -or $os -ne 'linux') { throw 'Start Docker with Linux containers.' }
$results = foreach ($name in ($Service | Select-Object -Unique)) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Write-Host "Testing $name"
    $status = 'Passed'
    try {
        $script = switch ($name) {
            'S3' { 'Test-MinIO.ps1' }
            'Azure' { 'Test-Azurite.ps1' }
            default { "Test-$name.ps1" }
        }
        $test = Join-Path $PSScriptRoot $script
        if ($name -eq 'S3') {
            & $test -Server Alpine -WithOpenSSH -Cli $Cli | Out-Host
            & $test -Server Bitnami | Out-Host
        } else {
            & $test | Out-Host
        }
    } catch {
        $status = 'Failed'
        Write-Warning "$name failed. $($_.Exception.Message)"
    }
    [pscustomobject]@{ Service = $name; Result = $status; Seconds = [math]::Round($timer.Elapsed.TotalSeconds, 1) }
}
$results | Format-Table -AutoSize | Out-Host
if ($results | Where-Object Result -eq 'Failed') { throw 'Protocol checks failed. See the output above.' }
