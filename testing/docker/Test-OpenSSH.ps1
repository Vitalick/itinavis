#Requires -Version 7.3
<#
.SYNOPSIS
    Check Itinavis against a disposable loopback OpenSSH container.
.DESCRIPTION
    Requires Docker and the Rust workspace dependencies. The optional
    callback runs while the fixture is alive, with a temporary known_hosts file.
    Never print the fixture object, since it includes a one-time password.
.EXAMPLE
    ./testing/docker/Test-OpenSSH.ps1
.EXAMPLE
    ./testing/docker/Test-OpenSSH.ps1 -WithUI
.EXAMPLE
    ./testing/docker/Test-OpenSSH.ps1 -WithSudo
.EXAMPLE
    ./testing/docker/Test-OpenSSH.ps1 -CallbackOnly -Callback {
        param($Ssh)
        Write-Host "Testing SFTP on loopback port $($Ssh.Port)"
        # Use $Ssh.User, $Ssh.Password and $Ssh.Workspace for your client.
    }
#>
[CmdletBinding()]
param(
    [scriptblock] $Callback,
    [switch] $CallbackOnly,
    [switch] $WithUI,
    [switch] $WithSudo,
    [ValidatePattern('^[a-z0-9][a-z0-9-]{0,62}$')] [string] $HostName = 'itinavis-test',
    [ValidateRange(5, 180)] [int] $StartupSeconds = 60
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($CallbackOnly -and -not $Callback) {
    throw 'CallbackOnly requires a callback.'
}
if ($WithSudo -and $Callback) {
    throw 'The separate sudo SFTP test cannot be combined with a callback.'
}
$Image = 'lscr.io/linuxserver/openssh-server@sha256:46f115de7c251558297e7e87566fc3fc08544b63e55502b5cf294454db5d29d1'
$Manifest = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../Cargo.toml')).Path
if (!$CallbackOnly) {
    $buildPlugins = Join-Path $PSScriptRoot '../../packaging/Build-Plugins.ps1'
    if ($WithUI) {
        & $buildPlugins -Offline | Out-Null
    } else {
        & $buildPlugins -Offline -Name ssh,sftp | Out-Null
    }
}
$DockerCommand = (Get-Command docker -CommandType Application | Select-Object -First 1).Source
$ContainerName = 'itinavis-ssh-' + [guid]::NewGuid().ToString('N')
$ContainerId = $null
$LocalAddress = '127.0.0.1'
$Login = 'itinavis'
$Secret = [Convert]::ToHexString([System.Security.Cryptography.RandomNumberGenerator]::GetBytes(24))
$TestEnv = @{}
$ProfileRoot = [System.IO.Directory]::CreateTempSubdirectory('itinavis-ssh-').FullName
$TrustPath = Join-Path $ProfileRoot 'known_hosts'

function Test-LocalSshReady {
    param([int] $Port)
    $client = [System.Net.Sockets.TcpClient]::new()
    try {
        if (-not $client.ConnectAsync($LocalAddress, $Port).Wait(1200)) { return $false }
        $stream = $client.GetStream()
        $stream.ReadTimeout = 1500
        $reader = [System.IO.StreamReader]::new($stream)
        try {
            return $reader.ReadLine() -like 'SSH-2.0-OpenSSH*'
        } finally {
            $reader.Dispose()
        }
    } catch {
        return $false
    } finally {
        $client.Dispose()
    }
}

try {
    # Use Docker's env-name form to avoid exposing the password in arguments.
    $PreviousPassword = [Environment]::GetEnvironmentVariable('USER_PASSWORD')
    try {
        [Environment]::SetEnvironmentVariable('USER_PASSWORD', $Secret)
        $ArgsForDocker = @(
            'run', '--detach', '--rm', '--name', $ContainerName, '--hostname', $HostName,
            '--publish', '127.0.0.1::2222/tcp', '--tmpfs', '/config:rw,nosuid,nodev',
            '--env', "USER_NAME=$Login", '--env', 'PASSWORD_ACCESS=true',
            '--env', 'USER_PASSWORD', '--env', 'SUDO_ACCESS=false', $Image
        )
        $ContainerId = & $DockerCommand @ArgsForDocker
        if ($LASTEXITCODE -ne 0 -or $ContainerId -notmatch '^[a-f0-9]{64}$') {
            throw 'Could not start the disposable OpenSSH image.'
        }
    } finally {
        [Environment]::SetEnvironmentVariable('USER_PASSWORD', ($PreviousPassword ?? [NullString]::Value))
    }
    $Binding = & $DockerCommand port $ContainerId '2222/tcp'
    if ($LASTEXITCODE -ne 0 -or $Binding -notmatch '^127\.0\.0\.1:(\d+)$') {
        throw 'Docker did not publish a single loopback port.'
    }
    $SshPort = [int]$Matches[1]
    $Timer = [System.Diagnostics.Stopwatch]::StartNew()
    while (-not (Test-LocalSshReady -Port $SshPort)) {
        if ($Timer.Elapsed.TotalSeconds -ge $StartupSeconds) {
            throw 'OpenSSH did not become ready in time.'
        }
        Start-Sleep -Milliseconds 350
    }

    # Pin the host keys directly from the container we just created. Avoid the
    # user's SSH configuration and do not trust keys observed on the network.
    $PublicPaths = @(& $DockerCommand exec $ContainerId find /config -type f -name 'ssh_host_*_key.pub')
    if ($LASTEXITCODE -ne 0 -or $PublicPaths.Count -eq 0) {
        throw 'The container did not provide SSH public host keys.'
    }
    $Records = foreach ($PublicPath in $PublicPaths) {
        if ($PublicPath -notmatch '^/config/(?:[a-zA-Z0-9_-]+/)*ssh_host_[a-z0-9]+_key\.pub$') {
            throw 'Unexpected public host key path.'
        }
        $PublicKey = & $DockerCommand exec $ContainerId cat $PublicPath
        if ($LASTEXITCODE -ne 0 -or $PublicKey -notmatch '^(ssh-ed25519|ssh-rsa|ecdsa-sha2-\S+)\s+([A-Za-z0-9+/=]+)') {
            throw 'Invalid OpenSSH public host key.'
        }
        "[$LocalAddress]:$SshPort $($Matches[1]) $($Matches[2])"
    }
    [System.IO.File]::WriteAllLines($TrustPath, [string[]]$Records, [System.Text.Encoding]::ASCII)
    $Fixture = [pscustomobject]@{
        Host = $LocalAddress
        Port = $SshPort
        User = $Login
        Password = $Secret
        Workspace = $ProfileRoot
        KnownHosts = $TrustPath
        Container = $ContainerId
    }
    $Values = @{
        ITINAVIS_WORKSPACE = $ProfileRoot
        ITINAVIS_TEST_SSH_HOST = $LocalAddress
        ITINAVIS_TEST_SSH_PORT = "$SshPort"
        ITINAVIS_TEST_SSH_USER = $Login
        ITINAVIS_TEST_SSH_PASSWORD = $Secret
    }
    foreach ($Key in $Values.Keys) {
        $TestEnv[$Key] = [Environment]::GetEnvironmentVariable($Key)
        [Environment]::SetEnvironmentVariable($Key, $Values[$Key])
    }
    Write-Host "OpenSSH ready at $Binding with $(@($Records).Count) pinned host keys"
    if (-not $CallbackOnly) {
        # The stock image disables TCP forwarding. Enable only the loopback
        # ports used by this test, after the disposable daemon has started.
        $ConfigureForwards = @'
cfg=/config/sshd/sshd_config
sed -i 's/^AllowTcpForwarding no$/AllowTcpForwarding yes\nPermitOpen 127.0.0.1:24073 127.0.0.1:2222\nPermitListen 127.0.0.1:24073/' "$cfg"
pid=$(ps -eo pid,args | awk '/[s]shd.pam: .*\[listener\]/ {print $1; exit}')
test -n "$pid"
kill -HUP "$pid"
'@
        & $DockerCommand exec --user 0:0 $ContainerId /bin/sh -ec ($ConfigureForwards.Replace("`r", ""))
        if ($LASTEXITCODE -ne 0) { throw 'Could not configure loopback-only forwarding in the OpenSSH fixture.' }
        $Timer.Restart()
        while (-not (Test-LocalSshReady -Port $SshPort)) {
            if ($Timer.Elapsed.TotalSeconds -ge $StartupSeconds) { throw 'OpenSSH did not reload in time.' }
            Start-Sleep -Milliseconds 250
        }
        & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ssh --lib openssh::live_openssh -- --ignored --exact --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'The Itinavis OpenSSH test failed.' }
        & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ssh --lib openssh::live_pty_interruption -- --ignored --exact
        if ($LASTEXITCODE -ne 0) { throw 'The SSH terminal lost its final output or reported an incorrect exit reason.' }
        & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ssh-client --lib live::roundtrip -- --ignored --exact
        if ($LASTEXITCODE -ne 0) { throw 'SSH/SFTP plugin roundtrip failed.' }
        & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ssh-client --lib live::keepalive::continuity -- --ignored --exact --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'SSH keepalive, recovery or disconnect diagnostics failed.' }
        if ($WithUI) {
            & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ui --bin itinavis-ui remote::attempt::tests::live_ssh_channel_modes_and_folder -- --ignored --exact
            if ($LASTEXITCODE -ne 0) { throw 'The SSH channel and working folder test failed.' }
            & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ui --bin itinavis-ui transfer::notifications::panes::live_f5_across_sftp_columns -- --ignored --exact
            if ($LASTEXITCODE -ne 0) { throw 'F5 transfers between SFTP panes failed.' }
            & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ui --bin itinavis-ui transfer::notifications::panes::live_permanent_delete_on_sftp -- --ignored --exact
            if ($LASTEXITCODE -ne 0) { throw 'Permanent deletion confirmation on SFTP failed.' }
            if ($IsWindows) {
                & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ui --bin itinavis-ui terminal::interaction_tests::windows::live_windows_scrollback -- --ignored --exact --nocapture
                if ($LASTEXITCODE -ne 0) { throw 'PowerShell and SSH scrollback failed.' }
            }
        }
        if ($WithSudo) {
            # All policy and file changes are confined to this disposable, unmounted
            # container. First verify refusal, then allow just that fixed executable.
            & $DockerCommand exec --user 0:0 $ContainerId mkdir -m 700 /var/lib/itinavis-sftp-fixture
            if ($LASTEXITCODE -ne 0) { throw 'Could not create the isolated SFTP test folder.' }
            $TestEnv['ITINAVIS_TEST_SFTP_SUDO'] = [Environment]::GetEnvironmentVariable('ITINAVIS_TEST_SFTP_SUDO')
            foreach ($Policy in @('denied', 'password', 'allowed')) {
                if ($Policy -ne 'denied') {
                    $Tag = if ($Policy -eq 'password') { 'PASSWD' } else { 'NOPASSWD' }
                    $Setup = 'umask 0337; echo ''itinavis ALL=(root) {0}: /usr/lib/ssh/sftp-server ""'' > /etc/sudoers.d/itinavis-sftp-test && /usr/sbin/visudo -c -q' -f $Tag
                    & $DockerCommand exec --user 0:0 $ContainerId /bin/sh -ec $Setup
                    if ($LASTEXITCODE -ne 0) { throw 'Could not configure the isolated SFTP test policy.' }
                }
                [Environment]::SetEnvironmentVariable('ITINAVIS_TEST_SFTP_SUDO', $Policy)
                & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ssh --lib openssh::live_sudo_sftp -- --ignored --exact --nocapture
                if ($LASTEXITCODE -ne 0) { throw "SFTP sudo test failed for policy $Policy." }
                & cargo test --manifest-path $Manifest --locked --offline -p itinavis-ssh-client --lib live::sudo -- --ignored --exact
                if ($LASTEXITCODE -ne 0) { throw "SFTP plugin sudo test failed for policy $Policy." }
            }
        }
    }
    if ($Callback) { & $Callback $Fixture }
} finally {
    foreach ($Key in $TestEnv.Keys) {
        [Environment]::SetEnvironmentVariable($Key, ($TestEnv[$Key] ?? [NullString]::Value))
    }
    try {
        if ($ContainerId -and $ContainerId -match '^[a-f0-9]{64}$') {
            & $DockerCommand rm --force --volumes $ContainerId | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "Check cleanup for test container $ContainerName." }
        }
    } finally {
        $TempParent = [System.IO.Path]::TrimEndingDirectorySeparator([System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()))
        $Resolved = (Resolve-Path -LiteralPath $ProfileRoot).Path
        if ($Resolved -ne $ProfileRoot -or [System.IO.Path]::GetDirectoryName($Resolved) -ne $TempParent -or
            [System.IO.Path]::GetFileName($Resolved) -notlike 'itinavis-ssh-*' -or
            (Get-Item -LiteralPath $Resolved).Attributes.HasFlag([System.IO.FileAttributes]::ReparsePoint)) {
            throw 'Refusing to remove an unexpected temporary path.'
        }
        Remove-Item -LiteralPath $Resolved -Force -Recurse
    }
}
