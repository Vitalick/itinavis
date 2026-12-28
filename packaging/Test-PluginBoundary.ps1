#Requires -Version 7.2
# Check the graph linked into the applications separately from the graph of
# plugin crates and their test fixtures. Keep facade crates and SDKs legal.
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    # Selective builds must stage dependencies first and never pull in optional providers.
    . "$PSScriptRoot/PluginNames.ps1"
    $ext = if ($IsWindows) { 'dll' } elseif ($IsMacOS) { 'dylib' } else { 'so' }
    $catalog = Get-ItinavisModuleNames $ext
    $count = if ($IsWindows) { 20 } else { 18 }
    if ($catalog.Count -ne $count -or $catalog['network'] -cne "service-network.$ext") {
        throw "Unexpected native module layout for $ext."
    }
    foreach ($case in @(
        @{ Request='http'; Expect='network,webdav,http' }
        @{ Request='s3'; Expect='network,s3' }
        @{ Request='ftp'; Expect='ftp' }
        @{ Request='sftp'; Expect='ssh,sftp' }
        @{ Request=@('webdav','s3','network'); Expect='network,webdav,s3' }
    )) {
        $selection = Get-ItinavisModuleNames $ext $case.Request
        if (($selection.Keys -join ',') -cne $case.Expect) {
            throw "Unexpected dependencies for $($case.Request): $($selection.Keys -join ', ')"
        }
    }
    $engines = @(
        'itinavis-ssh', 'russh', 'russh-sftp', 'ssh-key',
        'itinavis-s3', 'aws-sigv4', 'aws-credential-types', 'rusqlite', 'libsqlite3-sys',
        'itinavis-compat', 'oxc_codegen', 'oxc_parser', 'malva'
    )
    function Get-ItinavisDependencies([string]$hostPackage, [string]$ConsumersOf) {
        $options = @()
        if ($ConsumersOf) { $options = @('--invert', $ConsumersOf, '--depth', '1') }
        $graph = cargo tree --locked -p $hostPackage --edges normal --prefix none --format '{p}' @options
        if ($LASTEXITCODE) { throw "Cannot inspect dependencies of $hostPackage" }
        $names = @($graph | ForEach-Object { ($_ -split ' ',2)[0] } | Sort-Object -Unique)
        if ($ConsumersOf) { return $names | Where-Object { $_ -ne $ConsumersOf } }
        if ($hostPackage -notin $names) { throw "No dependency tree for $hostPackage" }
        return $names
    }
    foreach ($hostPackage in 'itinavis-ui', 'itinavis-cli') {
        $names = Get-ItinavisDependencies $hostPackage
        $blocked = $engines
        if ($hostPackage -eq 'itinavis-ui' -and 'ssh-key' -in $names) {
            # The public key assistant reads .pub files locally. The SSH engine stays in its plugin.
            $features = cargo tree --locked -p itinavis-ui --edges normal --invert ssh-key --depth 0 --prefix none --format '{f}'
            if ($LASTEXITCODE) { throw 'Cannot inspect UI ssh-key features' }
            $consumers = Get-ItinavisDependencies $hostPackage -ConsumersOf 'ssh-key'
            if ($features -ceq 'alloc,ecdsa' -and ($consumers -join ',') -ceq $hostPackage) {
                $blocked = $engines | Where-Object { $_ -ne 'ssh-key' }
            }
        }
        $leaks = @($names | Where-Object { $_ -in $blocked -or $_ -like 'itinavis-*-plugin' -or
            $_ -in 'pulldown-cmark','yaml-rust' })
        if ($leaks.Count) { throw "$hostPackage links plugin implementations: $($leaks -join ', ')" }
        foreach ($shared in 'itinavis-network-tls','rustls','ring') {
            if ($shared -notin $names) { throw "$hostPackage is missing the shared TLS dependency $shared" }
        }
        Write-Output "$hostPackage has no embedded SQL, SSH, S3 or native plugin engine dependency."
    }
    # GPUI needs images for the app itself. Only the viewer's direct
    # dependencies must stay independent of the document decoders.
    $deps = cargo tree --locked -p itinavis-viewer --depth 1 --edges normal --prefix none --format '{p}'
    if ($LASTEXITCODE) { throw 'Cannot inspect viewer dependencies' }
    $decoders = @($deps | Where-Object { $_ -match '^(image|windows|pulldown-cmark|yaml-rust|serde_json|toml_edit|csv|malva|oxc_parser|resvg) ' })
    if ($decoders.Count) { throw "Viewer embeds decoders: $($decoders -join ', ')" }
    $providers = @{
        ssh = @('itinavis-ssh', 'russh', 'ssh-key')
        sftp = @('russh-sftp')
        s3 = @('itinavis-s3', 'aws-sigv4', 'aws-credential-types', 'itinavis-network-sdk')
        sql = @('rusqlite', 'libsqlite3-sys')
        ftp = @('itinavis-tls-sdk')
        http = @()
        network = @('hyper', 'itinavis-network-sdk', 'itinavis-tls-sdk')
        webdav = @('itinavis-network-sdk')
        analysis = @()
        import = @()
        json = @()
        yaml = @('yaml-rust')
        markdown = @('pulldown-cmark')
        toml = @('toml_edit')
        image = @('image')
        pdf = @()
        table = @('csv')
        svg = @('resvg')
        web = @('oxc_parser','oxc_codegen','malva')
        compat = @(if ($IsWindows) { 'itinavis-compat' })
    }
    foreach ($id in $providers.Keys) {
        $name = "itinavis-$id-plugin"
        $names = Get-ItinavisDependencies $name
        $expected = $providers[$id]
        $usesSharedTls = $id -in 's3','ftp','webdav','http','network'
        $blockedTls = @('rustls','ring','hyper-rustls','tokio-rustls')
        if ($usesSharedTls -and 'ring' -in $names) {
            # Workspace protection uses ring independently of the shared TLS service.
            $consumers = Get-ItinavisDependencies $name -ConsumersOf 'ring'
            if (($consumers -join ',') -ceq 'itinavis-config') {
                $blockedTls = $blockedTls | Where-Object { $_ -ne 'ring' }
            }
        }
        $leaks = @($names | Where-Object {
            ($_ -in $engines -and $_ -notin $expected) -or $_ -like 'gpui*' -or
            $_ -eq 'itinavis-network-tls' -or ($id -ne 'network' -and $_ -in 'hyper','hyper-util') -or
            ($usesSharedTls -and $_ -in $blockedTls) -or
            ($_ -like 'itinavis-*-plugin' -and $_ -ne $name)
        })
        if ($leaks.Count) { throw "$name embeds unexpected dependencies: $($leaks -join ', ')" }
        foreach ($engine in $expected) {
            if ($engine -notin $names) { throw "$name is missing $engine" }
        }
        Write-Output "$name dependency boundary verified."
    }
} finally {
    Pop-Location
}
