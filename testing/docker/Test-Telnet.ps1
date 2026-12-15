#Requires -Version 7.3
# Linux Docker, access to Debian packages and
# cached Cargo dependencies are required. No host files are mounted.
[CmdletBinding()]
param(
    [string] $Image = 'golang:1.26-trixie@sha256:aae9c439b447d24c93ee483408992857cf39a3fb6ab7fe53affc65d834891fa8',
    [ValidateRange(10, 300)] [int] $StartupSeconds = 150
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandArgumentPassing = 'Standard'
$PSNativeCommandUseErrorActionPreference = $true
$Repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$Name = 'itinavis-telnet-' + [guid]::NewGuid().ToString('N')
$Container = $null
$Ca = Join-Path ([System.IO.Path]::GetTempPath()) "$Name.pem"

# telnetd starts a single-purpose PTY probe instead of login. It accepts a
# fixed set of bytes, never executes commands and has no access to passwords.
$Setup = @'
export DEBIAN_FRONTEND=noninteractive
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod +x /usr/sbin/policy-rc.d
apt-get -qq -o Acquire::Retries=1 update
apt-get -qq install --no-install-recommends inetutils-telnetd openbsd-inetd socat openssl
cat > /tmp/probe.c <<'EOF'
#include <grp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <termios.h>
#include <unistd.h>

int main(void) {
    alarm(20);
    if (setgroups(0, NULL) || setgid(65534) || setuid(65534)) return 1;
    struct termios mode;
    if (tcgetattr(0, &mode)) return 2;
    cfmakeraw(&mode);
    if (tcsetattr(0, TCSANOW, &mode)) return 3;
    const char *term = getenv("TERM");
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("READY %s\r\n", term && !strcmp(term, "vt220") ? "vt220" : "unknown");
    unsigned char input[4];
    for (size_t i = 0; i < sizeof(input); ++i) {
        if (read(0, &input[i], 1) != 1) return 4;
    }
    struct winsize grid;
    if (ioctl(0, TIOCGWINSZ, &grid)) return 5;
    printf("SIZE %ux%u BYTES ", grid.ws_col, grid.ws_row);
    if (!memcmp(input, "A\xff" "B", 3) && (input[3] == '\r' || input[3] == '\n')) {
        fwrite(input, 1, 3, stdout);
    } else {
        printf("invalid");
    }
    printf(" DONE\r\n");
    unsigned char quit;
    while (read(0, &quit, 1) == 1 && quit != 'Q') {}
    printf("BYE\r\n");
    /* Let telnetd drain the PTY before a fixture teardown. */
    while (read(0, &quit, 1) == 1) {}
    return 0;
}
EOF
gcc -Wall -Werror -O2 /tmp/probe.c -o /usr/local/bin/itinavis-probe
printf '%s\n' '127.0.0.1:2323 stream tcp nowait root /usr/sbin/telnetd telnetd --no-hostinfo --exec-login=/usr/local/bin/itinavis-probe' > /tmp/itinavis.inetd

# Keep private keys inside the disposable container. Both certificates have
# the same issuer, but only one covers the loopback IP used by the client.
umask 077
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=Itinavis-Telnet-CA \
    -keyout /tmp/ca.key -out /tmp/ca.pem 2>/dev/null
openssl req -new -newkey rsa:2048 -nodes -subj /CN=Itinavis-probe \
    -keyout /tmp/server.key -out /tmp/server.csr 2>/dev/null
issue_certificate() {
    printf 'subjectAltName=%s\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' "$2" > /tmp/server.ext
    openssl x509 -req -in /tmp/server.csr -CA /tmp/ca.pem -CAkey /tmp/ca.key \
        -set_serial "$1" -days 1 -extfile /tmp/server.ext -out "/tmp/server-$1.pem"
}
issue_certificate 1 IP:127.0.0.1
issue_certificate 2 DNS:mismatch.invalid
# Give telnetd a loopback peer in both modes. Its reverse DNS lookup should
# not depend on the DNS settings of the Docker Desktop gateway.
socat TCP4-LISTEN:2324,reuseaddr,fork TCP4:127.0.0.1:2323 &
socat OPENSSL-LISTEN:2992,pf=ip4,reuseaddr,fork,cert=/tmp/server-1.pem,key=/tmp/server.key,verify=0 TCP4:127.0.0.1:2323 &
socat OPENSSL-LISTEN:2993,pf=ip4,reuseaddr,fork,cert=/tmp/server-2.pem,key=/tmp/server.key,verify=0 TCP4:127.0.0.1:2323 &
exec /usr/sbin/inetd -d /tmp/itinavis.inetd
'@

try {
    $DockerArgs = @(
        'create', '--name', $Name,
        '--publish', '127.0.0.1::2324', '--publish', '127.0.0.1::2992',
        '--publish', '127.0.0.1::2993', $Image, 'sh', '-ec', ($Setup.Replace([string][char]13, ''))
    )
    $Container = docker @DockerArgs
    if ($Container -notmatch '^[a-f0-9]{64}$') { throw 'No Docker container ID.' }
    docker start $Container | Out-Null
    $Timer = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        if ((docker inspect --format '{{.State.Running}}' $Container) -ne 'true') {
            throw 'The Telnet fixture stopped unexpectedly.'
        }
        $Ready = docker exec $Container sh -c 'grep -Ec "^[ ]*[0-9]+: [0-9A-F]+:(0913|0914|0BB0|0BB1) [0-9A-F:]+ 0A " /proc/net/tcp || true'
        if ($Ready -eq '4') { break }
        if ($Timer.Elapsed.TotalSeconds -ge $StartupSeconds) { throw 'Telnet startup timed out.' }
        Start-Sleep -Seconds 1
    }
    docker cp "$($Container):/tmp/ca.pem" $Ca
    $TestProcess = [Diagnostics.ProcessStartInfo]::new((Get-Command cargo -CommandType Application | Select-Object -First 1).Source)
    $TestProcess.WorkingDirectory = $Repo
    $TestProcess.UseShellExecute = $false
    $TestProcess.Arguments = 'test --offline --locked -p itinavis-terminal-local --test telnet_docker -- --ignored --nocapture --test-threads=1'
    $Ports = @{
        ITINAVIS_TEST_TELNET = '2324/tcp'
        ITINAVIS_TEST_TELNET_TLS = '2992/tcp'
        ITINAVIS_TEST_TELNET_MISMATCH = '2993/tcp'
    }
    foreach ($Port in $Ports.GetEnumerator()) {
        $Address = docker port $Container $Port.Value
        if ($Address -notmatch '^127\.0\.0\.1:(\d+)$') { throw 'Expected a loopback port.' }
        $TestProcess.Environment[$Port.Key] = $Matches[1]
        Write-Host "$($Port.Key) on $Address"
    }
    $TestProcess.Environment['SSL_CERT_FILE'] = $Ca
    [void]$TestProcess.Environment.Remove('SSL_CERT_DIR')
    $Child = [Diagnostics.Process]::Start($TestProcess)
    try {
        $Child.WaitForExit()
        if ($Child.ExitCode -ne 0) { throw 'Telnet integration tests failed.' }
    } finally {
        $Child.Dispose()
    }
} catch {
    if ($Container -match '^[a-f0-9]{64}$') { docker logs --tail 25 $Container }
    throw
} finally {
    try {
        if ($Container -match '^[a-f0-9]{64}$') {
            docker rm --force --volumes $Container | Out-Null
        }
    } finally {
        if (Test-Path -LiteralPath $Ca) { Remove-Item -LiteralPath $Ca -Force }
    }
}
