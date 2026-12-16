#Requires -Version 7.2
[CmdletBinding()]
param([ValidateSet("preview", "stable")][string]$Channel = "preview", [switch]$CoreOnly)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $platform = ((rustc -vV) -match '^host: ') -replace '^host: ', ''
    if (!$platform) { throw 'Unable to identify Rust host' }
    $metadata = cargo metadata --format-version 1 --locked --offline --filter-platform "$platform" | ConvertFrom-Json -AsHashtable
    if ($LASTEXITCODE) { throw 'Build the release with cargo first.' }
    $version = ($metadata.packages | Where-Object name -eq 'itinavis-ui').version
    $base = "Itinavis-$version-$Channel-$platform"
    if ($CoreOnly) { $base = "Itinavis-$version-$Channel-core-$platform" }
    $output = Join-Path $metadata.target_directory "packages"
    [System.IO.Directory]::CreateDirectory($output) | Out-Null
    $stage = Join-Path $metadata.target_directory "release/package-staging" ([guid]::NewGuid().ToString('N'))
    [System.IO.Directory]::CreateDirectory($stage) | Out-Null
    $names = [Collections.Generic.List[string]]::new()
    function Add-ItinavisPackageFile([string]$Path, [string]$Name) {
        $target = Join-Path $stage $Name
        [System.IO.Directory]::CreateDirectory((Split-Path -Parent $target)) | Out-Null
        Copy-Item -LiteralPath $Path -Destination $target
        $names.Add($Name)
    }
    $binaries = @('itinavis-ui','itinavis-cli')
    $ext = if ($IsWindows) { 'dll' } elseif ($IsMacOS) { 'dylib' } else { 'so' }
    # Package the source-controlled list, never a user's third-party modules.
    . "$PSScriptRoot/PluginNames.ps1"
    $modules = @((Get-ItinavisModuleNames $ext).Values | Sort-Object)
    if (!$modules.Count) { throw 'No native plugin sources.' }
    if ($CoreOnly) {
        $modules = @()
    }
    # Refuse stale registration-only files left by an older build. The staged
    # library must match the Cargo provider even when packaging for macOS.
    $prefix = if ($IsWindows) { '' } else { 'lib' }
    foreach ($name in $modules) {
        $id = [IO.Path]::GetFileNameWithoutExtension($name) -creplace '^[a-z]+-', ''
        $staged = Join-Path $metadata.target_directory "release/plugins/$name"
        if (!(Test-Path -LiteralPath $staged -PathType Leaf) -or
            ((Get-Item -LiteralPath $staged).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Missing or linked $name. Run ./packaging/Build-Plugins.ps1 -Release."
        }
        $artifact = Join-Path $metadata.target_directory "release/${prefix}itinavis_$($id.Replace('-', '_'))_plugin.$ext"
        if (!(Test-Path -LiteralPath $artifact -PathType Leaf) -or
            (Get-FileHash -LiteralPath $artifact).Hash -ne (Get-FileHash -LiteralPath $staged).Hash) {
            throw "Stale native provider $id. Run ./packaging/Build-Plugins.ps1 -Release."
        }
    }
    if (!$IsMacOS) {
        foreach ($binary in $binaries) {
            $file = if ($IsWindows) { "$binary.exe" } else { $binary }
            Add-ItinavisPackageFile (Join-Path $metadata.target_directory "release/$file") $file
        }
        foreach ($name in $modules) {
            Add-ItinavisPackageFile (Join-Path $metadata.target_directory "release/plugins/$name") "plugins/$name"
        }
    }
    foreach ($path in 'README.md', 'README.ru.md', 'PLUGINS.md', 'PLUGINS.ru.md', 'crates/itinavis-cli/README.md', 'crates/itinavis-cli/README.ru.md',
        'sdk/itinavis-viewer-sdk/README.md','sdk/itinavis-viewer-sdk/README.ru.md','sdk/itinavis-viewer-sdk/src/languages.rs',
        'sdk/itinavis-viewer-sdk/examples/flow-syntax.rs','sdk/itinavis-viewer-sdk/examples/plugin.json') {
        Add-ItinavisPackageFile $path $path
    }
    if ($IsWindows) {
        foreach ($path in 'Portable.cmd','Install-Itinavis.ps1') {
            Add-ItinavisPackageFile (Join-Path $PSScriptRoot $path) $path
        }
    }
    $notices = [System.Text.StringBuilder]::new()
    $null = $notices.AppendLine('Itinavis')
    $null = $notices.AppendLine([System.IO.File]::ReadAllText((Join-Path $root 'LICENSE')))
    $null = $notices.AppendLine('Third-party components')
    if ($IsWindows -or $IsMacOS) {
        $null = $notices.AppendLine('Itinavis application icon')
        $null = $notices.AppendLine([System.IO.File]::ReadAllText((Join-Path $PSScriptRoot 'itinavis-icon.LICENSE')))
        $null = $notices.AppendLine()
    }
    # Cargo reports a null source for local patches as well as workspace members.
    foreach ($dep in ($metadata.packages | Where-Object { $_.source -or $_.name -in 'gpui-fast-windows','gpui-component','russh-sftp' } | Sort-Object name, version)) {
        $null = $notices.AppendLine("$($dep.name) $($dep.version)  $($dep.license)")
        $null = $notices.AppendLine("https://crates.io/crates/$($dep.name)/$($dep.version)")
        if ($dep.name -eq 'russh-sftp' -and !$dep.source) {
            $null = $notices.AppendLine('Itinavis exposes the underlying SFTP session to support cancellable directory reads.')
        }
        if ($dep.name -eq 'gpui-component' -and !$dep.source) {
            $null = $notices.AppendLine('Itinavis adds shared pointer and popup transitions, default button styling and text area identifiers.')
        }
        if ($dep.name -eq 'two-face') {
            # Include the upstream bat notice and all embedded syntax licenses
            # from two_face::acknowledgement::listing().for_syntaxes().
            $syntaxNotices = Join-Path $PSScriptRoot "two-face-$($dep.version).NOTICE"
            $null = $notices.AppendLine([System.IO.File]::ReadAllText($syntaxNotices))
        }
        $directory = Split-Path -Parent $dep.manifest_path
        $texts = Get-ChildItem -LiteralPath $directory -File | Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)([-._].*)?$' }
        foreach ($file in $texts) {
            $null = $notices.AppendLine([System.IO.File]::ReadAllText($file.FullName))
        }
        $null = $notices.AppendLine()
    }
    [System.IO.File]::WriteAllText((Join-Path $stage 'ThirdPartyNotices.txt'),$notices.ToString())
    $names.Add('ThirdPartyNotices.txt')
    if ($IsMacOS) {
        . (Join-Path $PSScriptRoot 'MacBundle.ps1')
        $release = Join-Path $metadata.target_directory 'release'
        $macFiles = New-ItinavisMacBundle -Stage $stage -Release $release -Version $version -Binaries $binaries -Modules $modules
        $names.AddRange([string[]]$macFiles)
    }
    $sums = foreach ($name in $names) {
        $hash = (Get-FileHash -LiteralPath (Join-Path $stage $name) -Algorithm SHA256).Hash
        "$hash  $name"
    }
    Set-Content -LiteralPath (Join-Path $stage 'SHA256SUMS') -Value $sums -Encoding ascii
    $names.Add('SHA256SUMS')
    if ($IsWindows) {
        $artifact = Join-Path $output "$base.zip"
        $candidate = "$stage.zip"
        [IO.Compression.ZipFile]::CreateFromDirectory($stage,$candidate)
        [IO.File]::Move($candidate,$artifact,$true)
        $zip = [IO.Compression.ZipFile]::OpenRead($artifact)
        try { $entries = $zip.Entries.FullName } finally { $zip.Dispose() }
    } else {
        $artifact = Join-Path $output "$base.tar.gz"
        tar -czf $artifact -C $stage @names
        if ($LASTEXITCODE) {throw 'Packaging failed'}
        $entries = tar -tzf $artifact
    }
    if (Compare-Object @($names) @($entries)) { throw 'Unexpected archive contents.' }
    if ($IsMacOS) {
        Test-ItinavisMacArchive -Archive $artifact -Scratch "$stage-check" -Binaries $binaries -Modules $modules
    }
    $sha = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash
    Set-Content -LiteralPath "$artifact.sha256" -Value "$sha  $(Split-Path -Leaf $artifact)" -Encoding ascii
    Write-Output $artifact
} finally {
    Pop-Location
}
