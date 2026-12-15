#Requires -Version 7.2
# Check the graph linked into the applications separately from the graph of
# plugin crates and their test fixtures. Keep facade crates and SDKs legal.
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    $engines = @(
        'itinavis-ssh', 'russh', 'russh-sftp', 'ssh-key',
        'itinavis-s3', 'aws-sigv4', 'aws-credential-types', 'rusqlite', 'libsqlite3-sys'
    )
    function Get-ItinavisDependencies([string]$hostPackage) {
        $graph = cargo tree --locked -p $hostPackage --edges normal --prefix none --format '{p}'
        if ($LASTEXITCODE) { throw "Cannot inspect dependencies of $hostPackage" }
        $names = @($graph | ForEach-Object { ($_ -split ' ',2)[0] } | Sort-Object -Unique)
        if ($hostPackage -notin $names) { throw "No dependency tree for $hostPackage" }
        return $names
    }
    foreach ($hostPackage in 'itinavis-ui', 'itinavis-cli') {
        $names = Get-ItinavisDependencies $hostPackage
        $leaks = @($names | Where-Object { $_ -in $engines -or $_ -like 'itinavis-*-plugin' })
        if ($leaks.Count) { throw "$hostPackage links plugin implementations: $($leaks -join ', ')" }
        Write-Output "$hostPackage has no embedded SQL, SSH, S3 or native plugin engine dependency."
    }
    $providers = @{
        ssh = @('itinavis-ssh', 'russh', 'ssh-key')
        sftp = @('russh-sftp')
        s3 = @('itinavis-s3', 'aws-sigv4', 'aws-credential-types')
        sql = @('rusqlite', 'libsqlite3-sys')
        ftp = @()
        webdav = @()
        analysis = @()
        import = @()
    }
    foreach ($id in $providers.Keys) {
        $name = "itinavis-$id-plugin"
        $names = Get-ItinavisDependencies $name
        $expected = $providers[$id]
        $leaks = @($names | Where-Object {
            ($_ -in $engines -and $_ -notin $expected) -or $_ -like 'gpui*' -or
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
