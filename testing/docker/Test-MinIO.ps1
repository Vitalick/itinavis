#Requires -Version 7.3
<#
.SYNOPSIS
    Run live S3 tests against a private, disposable MinIO bucket.
.EXAMPLE
    ./testing/docker/Test-MinIO.ps1 -WithOpenSSH
.EXAMPLE
    ./testing/docker/Test-MinIO.ps1 -Server Bitnami
#>
[CmdletBinding()]
param(
    [ValidateSet('Alpine','Bitnami')] [string] $Server = 'Alpine',
    [switch] $WithOpenSSH,
    [string] $Cli
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
# Alpine RELEASE.2025-10-15T17-29-55Z and Bitnami 2025.7.23-debian-12-r5.
$Tools = 'bitnamilegacy/minio@sha256:6dabb4a2088c9a79908de3bc05f4586c23ad2182c8908e7e3acbf61c1467fb20'
$Image = if ($Server -eq 'Alpine') { 'alpine/minio@sha256:cf23643a6cf9ce159c57643ceb88279e431262282428c9e0bf3a7ef1a97e84b4' } else { $Tools }
$Instance = 'itinavis-test-' + [guid]::NewGuid().ToString('N')
$Id = $null
$SavedEnv = @{}
function Set-FixtureValue([string] $Key, $Value) {
    if (!$SavedEnv.ContainsKey($Key)) { $SavedEnv[$Key] = [Environment]::GetEnvironmentVariable($Key) }
    [Environment]::SetEnvironmentVariable($Key, ($Value ?? [NullString]::Value))
}
function Invoke-FixtureAdmin([string] $Script) {
    $argsForDocker = @(
        'run', '--rm', '--network', "container:$Id", '--entrypoint', '/bin/sh',
        '-e','MC_HOST_lab','-e','ITINAVIS_MINIO_TEST_BUCKET','-e','ITINAVIS_LIMITED_KEY','-e','ITINAVIS_LIMITED_SECRET',
        '-e','MC_CONFIG_DIR=/tmp/mc', $Tools, '-ec', ($Script.Replace("`r", ''))
    )
    & docker @argsForDocker
    if ($LASTEXITCODE) {throw 'MinIO fixture administration failed'}
}

function Test-StorageRoundTrip($Ssh) {
    $destination = "$($Ssh.User)@$($Ssh.Host):$($Ssh.Port)"
    Set-FixtureValue 'ITINAVIS_SSH_TARGET' $destination
    Set-FixtureValue 'ITINAVIS_SSH_PASSWORD' $Ssh.Password
    Set-FixtureValue 'ITINAVIS_SSH_AGENT' $null
    Set-FixtureValue 'ITINAVIS_SSH_KEY' $null
    $local = $Ssh.Workspace
    $file = 'Тест 100% + data.bin'
    $source = Join-Path $local $file
    $returned = Join-Path $local 'returned'
    [IO.Directory]::CreateDirectory($returned) | Out-Null
    $data = [Security.Cryptography.RandomNumberGenerator]::GetBytes(9 * 1024 * 1024 + 97)
    [IO.File]::WriteAllBytes($source, $data)
    $hash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    $encoded = [uri]::EscapeDataString($file)
    $bucket = "s3://$Instance/bridge/"
    $sshDir = "sftp://$destination/tmp"
    $legs = @(
        @{ source = $source; target = $bucket },
        @{ source = "$bucket$encoded"; target = $sshDir },
        @{ source = "$sshDir/$encoded"; target = $returned }
    )
    foreach ($leg in $legs) {
        $cliArgs = @('--workspace', $local, 'copy', $leg.source, '--to', $leg.target)
        $preview = & $Cli @cliArgs | ConvertFrom-Json
        if ($LASTEXITCODE -or $preview.applied -or $preview.bytes -ne $data.Length) {throw "Unexpected preview for $($leg.source): $($preview | ConvertTo-Json -Compress)"}
        $answer = & $Cli @cliArgs --apply | ConvertFrom-Json
        if ($LASTEXITCODE -or !$answer.applied -or $answer.completed -ne 1 -or $answer.bytes -ne $data.Length) {throw "Copy failed for $($leg.source): $($answer | ConvertTo-Json -Compress)"}
    }
    $final = (Get-FileHash -LiteralPath (Join-Path $returned $file) -Algorithm SHA256).Hash
    if ($hash -ne $final) {throw 'S3/SFTP round trip changed the bytes'}
    $remoteHash = & docker exec $Ssh.Container sha256sum "/tmp/$file"
    if ($LASTEXITCODE -or ($remoteHash -split ' ')[0] -ne $hash) {throw 'SSH server hash mismatch'}
    $s3Hash = Invoke-FixtureAdmin 'mc cat "lab/$ITINAVIS_MINIO_TEST_BUCKET/bridge/Тест 100% + data.bin" | sha256sum'
    if (($s3Hash -split ' ')[0] -ne $hash) {throw 'S3 server hash mismatch'}
    Write-Host "Disk -> S3 -> SFTP -> disk verified by CLI, mc and sha256sum. $($data.Length) bytes SHA256 $hash"
}

Push-Location $Root
try {
    if ($WithOpenSSH -and !$Cli) {
        & ./packaging/Build-Plugins.ps1 -Offline -Name s3,ssh,sftp | Out-Null
        & cargo build --locked --offline --quiet -p itinavis-cli
        if ($LASTEXITCODE) {throw 'CLI build failed'}
        $Cli = Join-Path $Root $(if ($IsWindows) {'target/debug/itinavis-cli.exe'} else {'target/debug/itinavis-cli'})
    } else {
        & ./packaging/Build-Plugins.ps1 -Offline -Name s3 | Out-Null
    }
    if ($WithOpenSSH) { $Cli = (Resolve-Path -LiteralPath $Cli).Path }
    $admin = 'iti' + [guid]::NewGuid().ToString('N').Substring(0,12)
    $secret = [guid]::NewGuid().ToString('N')
    Set-FixtureValue 'MINIO_ROOT_USER' $admin
    Set-FixtureValue 'MINIO_ROOT_PASSWORD' $secret
    Set-FixtureValue 'MC_HOST_lab' "http://$admin`:$secret@127.0.0.1:9000"
    Set-FixtureValue 'ITINAVIS_MINIO_TEST_BUCKET' $Instance
    Set-FixtureValue 'ITINAVIS_LIMITED_KEY' ('scope'+[guid]::NewGuid().ToString('N').Substring(0,10))
    Set-FixtureValue 'ITINAVIS_LIMITED_SECRET' ([guid]::NewGuid().ToString('N'))
    $run = @(
        'run', '--rm', '-d', '--name', $Instance, '-p', '127.0.0.1::9000/tcp',
        '-e', 'MINIO_ROOT_USER', '-e', 'MINIO_ROOT_PASSWORD', '-e', 'MINIO_BROWSER=off',
        '-e', 'MINIO_UPDATE=off', '--entrypoint', 'minio', $Image, 'server', '/tmp/iti-storage', '--address', ':9000'
    )
    $Id = & docker @run
    if ($LASTEXITCODE -or $Id -notmatch '^[a-f0-9]{64}$') { throw 'Could not start MinIO' }
    $binding = & docker port $Id '9000/tcp'
    if ($LASTEXITCODE -or $binding -notmatch '^127\.0\.0\.1:(\d+)$') { throw 'Unexpected Docker port' }
    Set-FixtureValue 'ITINAVIS_MINIO_TEST_PORT' $Matches[1]
    Set-FixtureValue 'ITINAVIS_S3_ENDPOINT' "http://$binding"
    Set-FixtureValue 'ITINAVIS_S3_PATH_STYLE' '1'
    Set-FixtureValue 'ITINAVIS_S3_ANONYMOUS' $null
    Set-FixtureValue 'AWS_PROFILE' $null
    Set-FixtureValue 'AWS_SESSION_TOKEN' $null
    Set-FixtureValue 'AWS_REGION' 'us-east-1'
    Set-FixtureValue 'AWS_ACCESS_KEY_ID' $admin
    Set-FixtureValue 'AWS_SECRET_ACCESS_KEY' $secret
    $ready = $false
    for ($i=0; $i -lt 60; $i++) {
        try {
            $r=Invoke-WebRequest -Uri "http://$binding/minio/health/ready" -NoProxy -TimeoutSec 2 -MaximumRedirection 0
            if ($r.StatusCode -eq 200) { $ready=$true; break }
        } catch { Start-Sleep -Milliseconds 250 }
    }
    if (!$ready) { throw 'MinIO did not become ready' }
    Invoke-FixtureAdmin @'
b="$ITINAVIS_MINIO_TEST_BUCKET"
mc mb "lab/$b" >/dev/null
mc mb "lab/$b-plain" >/dev/null
mc version enable "lab/$b" >/dev/null
printf "allowed" | mc pipe "lab/$b/allowed/example.txt" >/dev/null
printf "hidden" | mc pipe "lab/$b/denied/example.txt" >/dev/null
printf "metadata" > /tmp/original.txt
mc cp --attr "Note=example" /tmp/original.txt "lab/$b/tagged/source.txt" >/dev/null
mc tag set "lab/$b/tagged/source.txt" "project=itinavis" >/dev/null
cat > /tmp/limited.json <<EOF
{"Version":"2012-10-17","Statement":[
{"Effect":"Allow","Action":["s3:ListBucket"],"Resource":["arn:aws:s3:::$b"],"Condition":{"StringLike":{"s3:prefix":["allowed/*"]}}},
{"Effect":"Allow","Action":["s3:GetObject"],"Resource":["arn:aws:s3:::$b/allowed/*"]}
]}
EOF
mc admin user add lab "$ITINAVIS_LIMITED_KEY" "$ITINAVIS_LIMITED_SECRET" >/dev/null
mc admin policy create lab scoped /tmp/limited.json >/dev/null
mc admin policy attach lab scoped --user "$ITINAVIS_LIMITED_KEY" >/dev/null
'@
    Write-Host "MinIO ($Server) ready on $binding"
    & cargo test --offline --locked -p itinavis-s3-client --test minio -- --ignored
    if ($LASTEXITCODE) { throw 'MinIO tests failed' }
    Invoke-FixtureAdmin @'
mc ls --incomplete --recursive "lab/$ITINAVIS_MINIO_TEST_BUCKET" >/tmp/uncommitted
test ! -s /tmp/uncommitted
echo "No incomplete uploads left"
'@
    if ($WithOpenSSH) {
        & (Join-Path $PSScriptRoot 'Test-OpenSSH.ps1') -CallbackOnly -Callback {
            param($Ssh)
            Test-StorageRoundTrip $Ssh
        }
    }
} finally {
    foreach ($key in $SavedEnv.Keys) { [Environment]::SetEnvironmentVariable($key, ($SavedEnv[$key] ?? [NullString]::Value)) }
    Pop-Location
    if ($Id -and $Id -match '^[a-f0-9]{64}$') {
        & docker rm --force --volumes $Id | Out-Null
        if ($LASTEXITCODE) { throw "Check the disposable container $Instance" }
    }
}
