#requires -Version 7.3
# Run with Docker Desktop (Linux containers) and Rust on PATH.
# Both document roots and private keys live on isolated tmpfs mounts. Only the
# authenticated test receives the temporary password and trusts the public CA.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot '../../packaging/Build-Plugins.ps1') -Offline -Name webdav | Out-Null
$PSNativeCommandArgumentPassing = 'Standard'
$image = 'httpd:2.4-trixie@sha256:9cf7522cf82993ba13c53f0a81ff3b4fff5ae2a7e50daaa95421fbf13f8ec82f'
$container = $null
$conf = [System.IO.Path]::GetTempFileName()
$ca = [System.IO.Path]::GetTempFileName()
Push-Location -LiteralPath (Join-Path $PSScriptRoot '../..')
try {
    $apache = @'
ServerName localhost
LoadModule dav_module modules/mod_dav.so
LoadModule dav_fs_module modules/mod_dav_fs.so
LoadModule ssl_module modules/mod_ssl.so
LoadModule socache_shmcb_module modules/mod_socache_shmcb.so
SSLSessionCache shmcb:/tmp/itinavis-session(512000)
Listen 443
DavLockDB /tmp/itinavis-locks
<VirtualHost *:80>
DocumentRoot "/usr/local/apache2/htdocs"
<Directory "/usr/local/apache2/htdocs">
    Dav On
    Require all granted
    AllowOverride None
    Options None
</Directory>
CustomLog /proc/self/fd/1 "itinavis-dav %m %>s"
</VirtualHost>
<VirtualHost *:443>
DocumentRoot "/usr/local/apache2/secure"
SSLEngine on
SSLCertificateFile /run/fixture/server.pem
SSLCertificateKeyFile /run/fixture/server.key
<Directory "/usr/local/apache2/secure">
    Dav On
    AuthType Basic
    AuthName "Itinavis test"
    AuthUserFile /run/fixture/users
    Require valid-user
    AllowOverride None
    Options None
</Directory>
CustomLog /proc/self/fd/1 "itinavis-dav-tls %m %>s"
</VirtualHost>
'@
    $start = @'
cd /run/fixture
umask 077
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=Itinavis-test-CA \
  -keyout ca.key -out ca.pem 2>/dev/null
openssl req -new -newkey rsa:2048 -nodes -subj /CN=127.0.0.1 \
  -keyout server.key -out server.csr 2>/dev/null
printf 'subjectAltName=IP:127.0.0.1,DNS:localhost\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' > server.ext
openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial \
  -days 1 -extfile server.ext -out server.pem
openssl rand -hex 24 > password
htpasswd -icB users dav-test < password
chmod 644 users
umask 022
cd /usr/local/apache2
exec httpd-foreground -c 'Include conf/extra/itinavis.conf'
'@
    [System.IO.File]::WriteAllText($conf, $apache, [System.Text.UTF8Encoding]::new($false))
    $run = @(
        'create', '--publish', '127.0.0.1::80', '--publish', '127.0.0.1::443',
        '--tmpfs', '/usr/local/apache2/htdocs:rw,noexec,nosuid,nodev,size=32m,mode=1777',
        '--tmpfs', '/usr/local/apache2/secure:rw,noexec,nosuid,nodev,size=32m,mode=1777',
        '--tmpfs', '/run/fixture:rw,noexec,nosuid,nodev,size=2m,mode=755',
        $image, 'sh', '-ec', ($start.Replace([string][char]13, ''))
    )
    $id = docker @run
    if ($LASTEXITCODE -ne 0 -or $id -notmatch '^[0-9a-f]{64}$') {
        throw 'Docker could not create the Apache fixture.'
    }
    $container = $id
    docker cp $conf "$($container):/usr/local/apache2/conf/extra/itinavis.conf"
    if ($LASTEXITCODE -ne 0) { throw 'Failed to supply the Apache configuration.' }
    docker start $container | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Failed to start Apache.' }
    $address = docker port $container 80/tcp
    if ($LASTEXITCODE -ne 0 -or $address -notmatch '^127\.0\.0\.1:(\d+)$') {
        throw 'Expected a single loopback port.'
    }
    $plainPort = $Matches[1]
    $secureAddress = docker port $container 443/tcp
    if ($LASTEXITCODE -ne 0 -or $secureAddress -notmatch '^127\.0\.0\.1:(\d+)$') {
        throw 'Expected a single TLS loopback port.'
    }
    $securePort = $Matches[1]
    $ready = $false
    for ($i = 0; $i -lt 50; $i++) {
        try {
            $result = Invoke-WebRequest -Method Options -Uri "http://$address/" -TimeoutSec 2 -MaximumRedirection 0 -UseBasicParsing
            if ($result.Headers['DAV']) { $ready = $true; break }
        } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $ready) { throw 'WebDAV did not become ready.' }
    docker exec $container cat /run/fixture/ca.pem | Set-Content -LiteralPath $ca -Encoding ascii
    if ($LASTEXITCODE -ne 0) { throw 'Cannot retrieve the temporary public CA.' }
    # Build before passing any temporary trust settings or credentials to a child.
    $artifacts = cargo test --locked --offline -p itinavis-webdav --test apache --no-run --message-format json
    if ($LASTEXITCODE -ne 0) { throw 'Failed to build WebDAV integration tests.' }
    $binary = @($artifacts | ConvertFrom-Json | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'apache' -and $_.profile.test -and $_.executable
    })
    if ($binary.Count -ne 1) { throw 'Expected one WebDAV test executable.' }
    foreach ($trusted in @($false, $true)) {
        $test = [Diagnostics.ProcessStartInfo]::new($binary[0].executable)
        $test.WorkingDirectory = (Get-Location).Path
        $test.UseShellExecute = $false
        # This test binary is launched directly below the Cargo profile.
        $test.Environment['CARGO_MANIFEST_DIR'] = (Resolve-Path -LiteralPath 'crates/itinavis-webdav').Path
        $test.Arguments = '--ignored --nocapture'
        $test.Environment['ITINAVIS_TEST_DAV_PORT'] = $plainPort
        $test.Environment['ITINAVIS_TEST_DAV_TLS_PORT'] = $securePort
        [void]$test.Environment.Remove('SSL_CERT_DIR')
        [void]$test.Environment.Remove('SSL_CERT_FILE')
        [void]$test.Environment.Remove('ITINAVIS_TEST_DAV_PASSWORD')
        if ($trusted) {
            $test.Arguments += ' --exact apache_webdav_and_https_basic_auth'
            $test.Environment['SSL_CERT_FILE'] = $ca
            $test.Environment['ITINAVIS_TEST_DAV_PASSWORD'] = docker exec $container cat /run/fixture/password
            if ($LASTEXITCODE -ne 0) { throw 'Missing disposable credentials.' }
        } else {
            $test.Arguments += ' --skip apache_webdav_and_https_basic_auth'
        }
        $process = [Diagnostics.Process]::Start($test)
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw 'The WebDAV integration test failed.' }
    }

    # The client can cap ordinary GET responses too. Check the HTTP status
    # at the server to prove both preview paths really negotiated ranges.
    $log = docker logs $container 2>&1
    foreach ($tag in @('itinavis-dav', 'itinavis-dav-tls')) {
        $partial = @($log | Select-String -SimpleMatch "$tag GET 206")
        if ($partial.Count -lt 2) { throw "Expected both partial responses for $tag." }
    }
    foreach ($method in @('PROPFIND', 'MKCOL')) {
        $denied = @($log | Select-String -SimpleMatch "itinavis-dav-tls $method 401")
        if ($denied.Count -ne 2) { throw "Expected two rejected $method requests." }
    }
    Write-Output 'Apache confirmed HTTP and HTTPS ranges and rejected missing and incorrect credentials.'
} catch {
    if ($container) { docker logs --tail 60 $container }
    throw
} finally {
    Pop-Location
    try {
        if ($container) {
            docker rm -f $container | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "Failed to clean up test container $container." }
        }
    } finally {
        Remove-Item -LiteralPath $conf -Force
        Remove-Item -LiteralPath $ca -Force
    }
}
