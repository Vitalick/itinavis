#requires -Version 7.3
# Requires Docker Linux containers, Debian package access, Rust and cached Cargo dependencies.
# An isolated, read-only ProFTPD server. No bind mounts or host trust-store changes.
[CmdletBinding()]
param(
    [string] $Image = 'golang:1.26-trixie@sha256:aae9c439b447d24c93ee483408992857cf39a3fb6ab7fe53affc65d834891fa8',
    [ValidateRange(1024, 65520)] [int] $FirstPassivePort = (Get-Random -Minimum 30000 -Maximum 48000)
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandArgumentPassing = 'Standard'
$PSNativeCommandUseErrorActionPreference = $true
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
& (Join-Path $repo 'packaging/Build-Plugins.ps1') -Offline -Name ftp | Out-Null
$name = 'itinavis-ftp-' + [guid]::NewGuid().ToString('N')
$last = $FirstPassivePort + 15
$container = $null
$ca = Join-Path ([IO.Path]::GetTempPath()) "$name.pem"

# Install Debian packages in this container only. Keep the CA key inside it.
$setup = @'
export DEBIAN_FRONTEND=noninteractive
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod +x /usr/sbin/policy-rc.d
apt-get -qq -o Acquire::Retries=1 update
apt-get -qq install --no-install-recommends proftpd-core proftpd-mod-crypto openssl
mkdir -p /srv/ftp/archive /run/proftpd
LC_ALL=C awk 'BEGIN { for (i = 0; i < 4096; i++) printf "%c", i % 256 }' > '/srv/ftp/archive/probe file.bin'
umask 077
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=Itinavis-test-CA \
  -keyout /tmp/ca.key -out /tmp/ca.pem 2>/dev/null
openssl req -new -newkey rsa:2048 -nodes -subj /CN=127.0.0.1 \
  -keyout /tmp/server.key -out /tmp/server.csr 2>/dev/null
printf 'subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' > /tmp/server.ext
openssl x509 -req -in /tmp/server.csr -CA /tmp/ca.pem -CAkey /tmp/ca.key \
  -CAcreateserial -days 1 -extfile /tmp/server.ext -out /tmp/server.pem
cat > /etc/proftpd/itinavis.conf <<EOF
ServerName Itinavis
ServerType standalone
DefaultServer on
UseIPv6 off
UseReverseDNS off
Port 2121
User nobody
Group nogroup
Include /etc/proftpd/modules.conf
<IfModule !mod_tls.c>
    LoadModule mod_tls.c
</IfModule>
LogFormat commands "%m %s"
<Global>
    ExtendedLog /var/log/ftp-test.log ALL commands
    PassivePorts $FIRST $LAST
    TLSEngine on
    TLSProtocol TLSv1.2 TLSv1.3
    TLSRSACertificateFile /tmp/server.pem
    TLSRSACertificateKeyFile /tmp/server.key
    TLSLog /var/log/ftp-tls.log
    RequireValidShell off
    <Limit WRITE>
        DenyAll
    </Limit>
    <Anonymous /srv/ftp>
        User ftp
        Group nogroup
        UserAlias anonymous ftp
    </Anonymous>
</Global>
<VirtualHost 0.0.0.0>
    Port 2990
    TLSOptions UseImplicitSSL
    TLSRequired on
</VirtualHost>
EOF
proftpd -t -c /etc/proftpd/itinavis.conf
exec proftpd -n -c /etc/proftpd/itinavis.conf
'@

try {
    $container = docker create --name $name --publish '127.0.0.1::2121' --publish '127.0.0.1::2990' `
        --publish "127.0.0.1:$FirstPassivePort-$last`:$FirstPassivePort-$last" `
        --env "FIRST=$FirstPassivePort" --env "LAST=$last" $Image sh -ec ($setup -replace "`r", '')
    if ($container -notmatch '^[a-f0-9]{64}$') { throw 'No Docker container ID.' }
    docker start $container | Out-Null
    $stop = [DateTime]::UtcNow.AddMinutes(3)
    while ((docker inspect --format '{{.State.Running}}' $container) -eq 'true') {
        # 0x0849 and 0x0BAE are the two control ports. 0A denotes LISTEN.
        if ((docker exec $container sh -c 'grep -Ec "^[ ]*[0-9]+: [0-9A-F]+:(0849|0BAE) [0-9A-F:]+ 0A " /proc/net/tcp || true') -eq '2') {
            break
        }
        if ([DateTime]::UtcNow -gt $stop) { throw 'ProFTPD startup timeout.' }
        Start-Sleep -Seconds 1
    }
    if ((docker inspect --format '{{.State.Running}}' $container) -ne 'true') { throw 'ProFTPD exited.' }
    docker cp "${container}:/tmp/ca.pem" $ca
    $test = [Diagnostics.ProcessStartInfo]::new((Get-Command cargo -CommandType Application | Select-Object -First 1).Source)
    $test.WorkingDirectory = $repo
    $test.UseShellExecute = $false
    $test.Arguments = 'test --offline --locked -p itinavis-ftp --test docker -- --ignored --nocapture'
    foreach ($port in @{ITINAVIS_TEST_FTP='2121/tcp'; ITINAVIS_TEST_FTPSI='2990/tcp'}.GetEnumerator()) {
        $address = docker port $container $port.Value
        if ($address -notmatch '^127\.0\.0\.1:(\d+)$') { throw 'Expected a loopback control port.' }
        $test.Environment[$port.Key] = $Matches[1]
    }
    $test.Environment['SSL_CERT_FILE'] = $ca
    [void]$test.Environment.Remove('SSL_CERT_DIR')
    $process = [Diagnostics.Process]::Start($test)
    $process.WaitForExit()
    if ($process.ExitCode -ne 0) { throw "FTP tests failed ($($process.ExitCode))." }

    $log = docker exec $container cat /var/log/ftp-test.log
    $expected = @{
        'EPSV 229'=9; 'MLSD 226'=3; 'RETR 226'=6; 'SIZE 213'=3; 'REST 350'=3
        'AUTH 234'=3; 'PROT 200'=6
    }
    foreach ($status in $expected.Keys) {
        $count = @($log -eq $status).Count
        if ($count -ne $expected[$status]) {
            throw "ProFTPD logged '$status' $count times, expected $($expected[$status])."
        }
    }
    Write-Output 'ProFTPD confirmed 9 passive data channels, 6 protected sessions and 3 REST downloads.'
}
catch {
    if ($container -match '^[a-f0-9]{64}$') {
        docker logs --tail 25 $container
        if ((docker inspect --format '{{.State.Running}}' $container) -eq 'true') {
            docker exec $container sh -c 'tail -n 25 /var/log/ftp-*.log || true'
        }
    }
    throw
}
finally {
    if (Test-Path -LiteralPath $ca) { Remove-Item -LiteralPath $ca }
    if ($container -match '^[a-f0-9]{64}$') { docker rm --force --volumes $container | Out-Null }
}
