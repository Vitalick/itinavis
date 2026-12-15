#Requires -Version 7.2
# Build the native providers as one Cargo graph. Stage only the exact library
# artifacts belonging to registered modules. Keep unrelated files intact.
[CmdletBinding(SupportsShouldProcess)]
param(
    [switch]$Release,
    [switch]$Offline,
    [ValidatePattern('^[a-z0-9][a-z0-9-]*$')]
    [string[]]$Name,
    [string]$Destination,
    [ValidatePattern('^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$')]
    [string]$Target,
    [string]$Rustc = $env:RUSTC,
    [string]$Linker = $env:RUSTC_LINKER
)
$ErrorActionPreference = 'Stop'
$profileInstall = !$Destination
if ($Destination) {
    $Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
}
if (!$Rustc) { $Rustc = 'rustc' }
$platform = $Target
if (!$platform) {
    $platform = ((& $Rustc -vV) -match '^host: ') -replace '^host: ', ''
    if ($LASTEXITCODE -or !$platform) { throw 'Unable to identify Rust host' }
}
$extension = if ($platform -match '-windows-') { 'dll' } elseif ($platform -match '-apple-darwin$') { 'dylib' } else { 'so' }
$prefix = if ($extension -eq 'dll') { '' } else { 'lib' }
$profile = if ($Release) { 'release' } else { 'debug' }
$linkerKey = "CARGO_TARGET_$($platform.ToUpperInvariant().Replace('-', '_'))_LINKER"
$previousLinker = [Environment]::GetEnvironmentVariable($linkerKey)
$previousRustc = $env:RUSTC

function Install-ItinavisLibrary([string]$Source, [string]$Output) {
    $file = Get-Item -LiteralPath $Source
    # Cargo normally hard-links its final output to a hashed artifact.
    if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.PSIsContainer -or !$file.Length) {
        throw "Invalid Cargo artifact: $Source"
    }
    $hash = (Get-FileHash -LiteralPath $Source).Hash
    if (Test-Path -LiteralPath $Output) {
        $current = Get-Item -LiteralPath $Output
        if (($current.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $current.PSIsContainer) {
            throw "Invalid plugin destination: $Output"
        }
        if ((Get-FileHash -LiteralPath $Output).Hash -eq $hash) { return }
    }
    # Replacing from a sibling lets a running client retain the old module
    # if the platform rejects a rename, without truncating its file.
    $temp = "$Output.$([guid]::NewGuid().ToString('N')).new"
    try {
        [IO.File]::Copy($Source, $temp)
        if ((Get-FileHash -LiteralPath $temp).Hash -ne $hash) { throw "Changed during build: $Source" }
        [IO.File]::Move($temp, $Output, $true)
    } finally {
        if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
    }
}

Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    . "$PSScriptRoot/PluginNames.ps1"
    $moduleNames = Get-ItinavisModuleNames $extension
    $providers = @($moduleNames.Keys | Where-Object { !$Name -or $_ -cin $Name } | Sort-Object)
    foreach ($id in $Name) {
        if ($id -cnotin $providers) { throw "No registered Cargo provider named '$id'." }
    }
    if (!$providers.Count) { throw 'No registered native providers.' }
    if ($Destination -and (!$Name -or $providers.Count -ne 1)) {
        throw 'An explicit destination is only supported for an individual module.'
    }
    if (!$PSCmdlet.ShouldProcess(($providers -join ', '), "Build $profile plugins for $platform")) { return }
    if ($Linker) { [Environment]::SetEnvironmentVariable($linkerKey, $Linker) }
    $env:RUSTC = $Rustc
    $options = @('build','--locked','--lib','--message-format','json-render-diagnostics')
    if ($Release) { $options += '--release' }
    if ($Offline) { $options += '--offline' }
    if ($Target) { $options += '--target', $Target }
    if ($profileInstall) { $options += '-p', 'itinavis-plugins' }
    foreach ($id in $providers) { $options += '-p', "itinavis-$id-plugin" }
    $artifacts = @{}
    & cargo @options | ForEach-Object {
        $entry = $_ | ConvertFrom-Json
        if ($entry.reason -eq 'compiler-artifact' -and 'cdylib' -in $entry.target.crate_types) {
            $artifacts[$entry.target.name] = @($entry.filenames)
        }
    }
    if ($LASTEXITCODE) { throw 'Cargo failed to build native plugins.' }
    $outputs = foreach ($id in $providers) {
        $library = "itinavis_$($id.Replace('-', '_'))_plugin"
        $paths = @($artifacts[$library] | Where-Object { $_ -and [IO.Path]::GetFileName($_) -ceq "$prefix$library.$extension" })
        if ($paths.Count -ne 1) { throw "Expected a unique $library.$extension Cargo artifact." }
        if (!$Destination) { $Destination = Join-Path (Split-Path -Parent $paths[0]) 'plugins' }
        [pscustomobject]@{ Source = $paths[0]; Output = (Join-Path $Destination $moduleNames[$id]) }
    }
    [IO.Directory]::CreateDirectory($Destination) | Out-Null
    if ([IO.File]::GetAttributes($Destination) -band [IO.FileAttributes]::ReparsePoint) {
        throw "Refusing to install plugins in a linked directory: $Destination"
    }
    foreach ($item in $outputs) {
        Install-ItinavisLibrary $item.Source $item.Output
        Write-Output $item.Output
    }
} finally {
    $env:RUSTC = $previousRustc
    if ($Linker) { [Environment]::SetEnvironmentVariable($linkerKey, $previousLinker) }
    Pop-Location
}
