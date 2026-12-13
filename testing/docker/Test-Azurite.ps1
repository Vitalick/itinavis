#Requires -Version 7.3
# Exercise the read-only Azure Blob mount through a real rclone executable.
# Requires Linux containers, Rust with cached dependencies, and rclone on PATH.
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandArgumentPassing = 'Standard'
$PSNativeCommandUseErrorActionPreference = $true
$image = 'mcr.microsoft.com/azure-storage/azurite@sha256:c26024d62bf4a5b88a40968afd217234c00e1fc9a4790dc6105d1ca7979f6eec'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$rclone = (Get-Command rclone -CommandType Application | Select-Object -First 1).Source
$cargo = (Get-Command cargo -CommandType Application | Select-Object -First 1).Source
$key = [Convert]::ToBase64String([Security.Cryptography.RandomNumberGenerator]::GetBytes(64))
$container = $null
$temp = [IO.Directory]::CreateTempSubdirectory('itinavis-azurite-')
$config = Join-Path $temp.FullName 'rclone.conf'

function Invoke-AzuriteFixtureCommand {
    param([string] $Program, [string[]] $Parameters)
    $info = [Diagnostics.ProcessStartInfo]::new($Program)
    $info.WorkingDirectory = $repo
    $info.UseShellExecute = $false
    foreach ($item in $Parameters) { $info.ArgumentList.Add($item) }
    foreach ($var in @($info.Environment.Keys)) {
        if ($var -match '^(RCLONE_|AZURE_)') { [void]$info.Environment.Remove($var) }
    }
    $info.Environment['RCLONE_CONFIG'] = $config
    $info.Environment['RCLONE_CONFIG_AZURITE_PROBE_KEY'] = $key
    $info.Environment['ITINAVIS_RCLONE'] = $rclone
    $info.Environment['ITINAVIS_TEST_AZURITE_PORT'] = $port
    $info.Environment['NO_PROXY'] = '127.0.0.1,localhost'
    $process = [Diagnostics.Process]::Start($info)
    try {
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw "Fixture command failed ($($process.ExitCode))." }
    } finally { $process.Dispose() }
}

try {
    # Give Azurite a random account key without exposing it in command lines.
    $previous = [Environment]::GetEnvironmentVariable('AZURITE_ACCOUNTS')
    try {
        [Environment]::SetEnvironmentVariable('AZURITE_ACCOUNTS', "itinavisdev:$key")
        $run = @(
            'create', '--publish', '127.0.0.1::10000', '--env', 'AZURITE_ACCOUNTS',
            '--tmpfs', '/data:rw,nosuid,nodev,noexec,size=32m,mode=1777',
            $image, 'azurite-blob', '--blobHost', '0.0.0.0', '--location', '/data'
        )
        $container = docker @run
    } finally {
        [Environment]::SetEnvironmentVariable('AZURITE_ACCOUNTS', ($previous ?? [NullString]::Value))
    }
    if ($container -notmatch '^[a-f0-9]{64}$') { throw 'No Docker container ID.' }
    docker start $container | Out-Null
    $address = docker port $container 10000/tcp
    if ($address -notmatch '^127\.0\.0\.1:(\d+)$') { throw 'Expected a loopback port.' }
    $port = $Matches[1]
    $ready = $false
    for ($i = 0; $i -lt 50; $i++) {
        if (docker logs $container | Select-String -SimpleMatch 'successfully listens') {
            $ready = $true
            break
        }
        Start-Sleep -Milliseconds 300
    }
    if (-not $ready) { throw 'Azurite did not become ready.' }

    $lines = @('[azurite_probe]', 'type = azureblob', 'account = itinavisdev', "endpoint = http://$address/itinavisdev", '')
    [IO.File]::WriteAllText($config, ($lines -join [char]10), [Text.UTF8Encoding]::new($false))
    $seed = Join-Path $temp.FullName 'seed'
    $archive = Join-Path $seed 'reports/архив'
    [void][IO.Directory]::CreateDirectory($archive)
    [IO.File]::WriteAllBytes((Join-Path $archive 'данные & #100%.bin'), [byte[]]((0..255) * 513))
    [IO.File]::WriteAllText((Join-Path $archive 'second.txt'), 'sibling')
    [IO.File]::WriteAllText((Join-Path $seed 'outside.bin'), 'outside')
    Invoke-AzuriteFixtureCommand $rclone @(
        'copy', '--config', $config, '--retries=1', '--low-level-retries=1',
        '--ask-password=false', '--rc=false', '--', $seed, 'azurite_probe:fixture'
    )
    $seedLines = @(docker logs $container).Count
    Invoke-AzuriteFixtureCommand $cargo @(
        'test', '--offline', '--locked', '-p', 'itinavis-rclone',
        '--test', 'azurite', '--', '--ignored', '--nocapture'
    )
    $log = @(docker logs $container | Select-Object -Skip $seedLines)
    if ($log -match '"(PUT|POST|DELETE|PATCH) ') {
        throw 'Unexpected write to the read-only mount.'
    }
    # rclone's Azure client encodes slashes inside the blob key as %2F.
    $get = '"GET /itinavisdev/fixture/reports(?:%2F|/)[^? ]+ HTTP/1\.1" '
    if (-not ($log -match ($get + '206 513\b'))) {
        throw 'Azure Blob did not confirm the requested 513-byte range.'
    }
    if (@($log -match ($get + '200 131328\b')).Count -ne 2) {
        throw 'Expected two complete downloads before and after the refused writes.'
    }
    Write-Output 'Azurite confirmed the read-only Azure Blob mount and a 513-byte partial GET.'
} finally {
    try {
        if ($container -match '^[a-f0-9]{64}$') {
            docker rm --force --volumes $container | Out-Null
        }
    } finally {
        $actual = (Resolve-Path -LiteralPath $temp.FullName).Path
        $parent = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path
        if ((Split-Path -Parent $actual) -ne $parent.TrimEnd('\','/') -or $temp.Name -notlike 'itinavis-azurite-*') {
            throw 'Unexpected temporary directory.'
        }
        Remove-Item -LiteralPath $actual -Recurse -Force
    }
}
