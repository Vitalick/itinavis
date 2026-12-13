#Requires -Version 7.3
# Anonymous GCS via rclone, restricted to a temporary fake-gcs-server on
# localhost. Requires Docker Linux containers and cached Cargo dependencies.
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandArgumentPassing = 'Standard'
$PSNativeCommandUseErrorActionPreference = $true
$image = 'fsouza/fake-gcs-server@sha256:797ce226d62f947c009dc40246b30cfb456b8473d8241407f9d6f2c04e4d69ef'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$rclone = (Get-Command rclone -CommandType Application | Select-Object -First 1).Source
$cargo = (Get-Command cargo -CommandType Application | Select-Object -First 1).Source
$container = $null
# The emulator embeds its public address in object metadata. Pick the host
# port before startup so that all generated download links are loopback URLs.
$probe = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
try {
    $probe.Start()
    $port = $probe.LocalEndpoint.Port
} finally { $probe.Stop() }
$address = "127.0.0.1:$port"
$base = "http://$address"
$config = [IO.Path]::GetTempFileName()
try {
    $run = @(
        'create', '--publish', "$($address):4443", $image,
        '-backend', 'memory', '-scheme', 'http', '-public-host', $address, '-external-url', $base
    )
    $container = docker @run
    if ($container -notmatch '^[a-f0-9]{64}$') { throw 'No Docker container ID.' }
    docker start $container | Out-Null
    if ((docker port $container 4443/tcp) -ne $address) { throw 'Unexpected Docker port.' }
    $http = @{NoProxy = $true; TimeoutSec = 3; MaximumRedirection = 0}
    $ready = $false
    for ($i = 0; $i -lt 50; $i++) {
        try {
            $result = Invoke-WebRequest @http -Uri "$base/storage/v1/b?project=fixture"
            if ($result.StatusCode -eq 200) { $ready = $true; break }
        } catch { Start-Sleep -Milliseconds 250 }
    }
    if (-not $ready) { throw 'fake-gcs-server did not become ready.' }
    $bucket = @{
        Uri = "$base/storage/v1/b?project=fixture"
        Body = '{"name":"fixture"}'
        ContentType = 'application/json'
    }
    Invoke-RestMethod @http @bucket -Method Post | Out-Null
    $objects = @{
        'reports/архив/данные & #100%.bin' = [byte[]]((0..255) * 513)
        'reports/архив/second.txt' = [Text.Encoding]::UTF8.GetBytes('sibling')
        'outside.bin' = [Text.Encoding]::UTF8.GetBytes('outside')
    }
    foreach ($object in $objects.GetEnumerator()) {
        $name = [Uri]::EscapeDataString($object.Key)
        $upload = "$base/upload/storage/v1/b/fixture/o?uploadType=media&name=$name"
        Invoke-RestMethod @http -Method Post -Uri $upload -ContentType 'application/octet-stream' -Body $object.Value | Out-Null
    }
    $seedLines = @(docker logs $container 2>&1).Count
    $profile = @(
        '[gcs_probe]', 'type = google cloud storage',
        'anonymous = true', 'env_auth = false', 'no_check_bucket = true',
        "endpoint = $base/storage/v1/", ''
    )
    [IO.File]::WriteAllText($config, ($profile -join [char]10), [Text.UTF8Encoding]::new($false))
    $info = [Diagnostics.ProcessStartInfo]::new($cargo)
    $info.WorkingDirectory = $repo
    $info.UseShellExecute = $false
    $info.Arguments = 'test --offline --locked -p itinavis-rclone --test gcs -- --ignored --nocapture'
    foreach ($var in @($info.Environment.Keys)) {
        if ($var -match '^(RCLONE_|GCLOUD_|GCE_|GOOGLE_|CLOUDSDK_|GCS_|(NO|ALL|HTTPS?|FTP)_PROXY$)') {
            [void]$info.Environment.Remove($var)
        }
    }
    # Disable requests to non-local hosts in the Go HTTP transport even
    # if a metadata URL were to point outside the disposable fixture.
    $info.Environment['HTTP_PROXY'] = 'http://127.0.0.1:0'
    $info.Environment['HTTPS_PROXY'] = 'http://127.0.0.1:0'
    $info.Environment['NO_PROXY'] = '127.0.0.1'
    $info.Environment['ITINAVIS_RCLONE'] = $rclone
    $info.Environment['RCLONE_CONFIG'] = $config
    $info.Environment['ITINAVIS_TEST_GCS_PORT'] = $port
    $process = [Diagnostics.Process]::Start($info)
    try {
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw 'The GCS integration test failed.' }
    } finally { $process.Dispose() }

    $log = @(docker logs $container 2>&1 | Select-Object -Skip $seedLines)
    if ($log -match '(PUT|POST|DELETE|PATCH) /') { throw 'Unexpected write to the read-only mount.' }
    if ($log -match 'outside\.bin') { throw 'Unexpected access outside the selected prefix.' }
    if (-not ($log -match 'GET /storage/v1/b/fixture/o\?.*prefix=reports%2F.* 200 ')) {
        throw 'Missing prefix-scoped listing.'
    }
    # fake-gcs-server records zero length for streamed responses. Verify
    # HTTP statuses here and compare all returned bytes in the Rust test.
    $reads = @($log -match 'GET /download/storage/v1/b/fixture/o/reports%2F.*alt=media ')
    if (@($reads -match ' 206 ').Count -ne 1) { throw 'Missing partial GET.' }
    if (@($reads -match ' 200 ').Count -ne 2) { throw 'Missing full downloads.' }
    Write-Output 'GCS passed with a prefix-scoped listing, a 513-byte preview and two full reads.'
} catch {
    if ($container -match '^[a-f0-9]{64}$') { docker logs --tail 30 $container 2>&1 | Select-String 'download/|level=ERROR' }
    throw
} finally {
    try {
        if ($container -match '^[a-f0-9]{64}$') {
            docker rm --force --volumes $container | Out-Null
        }
    } finally { Remove-Item -LiteralPath $config -Force }
}
