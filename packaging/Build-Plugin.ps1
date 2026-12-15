#Requires -Version 7.2
# Build one native plugin from this checkout without compiling the applications.
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('^[a-z0-9][a-z0-9-]*$')]
    [string]$Name,
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$Destination,
    [ValidatePattern('^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$')]
    [string]$Target,
    [switch]$Offline,
    [string]$Rustc = $env:RUSTC,
    [string]$Linker = $env:RUSTC_LINKER
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$modules = Get-ChildItem -LiteralPath (Join-Path $root 'plugins/modules') -File -Filter '*.rs'
$source = $modules | Where-Object BaseName -CEQ $Name
if (!$source) { throw "Unknown native plugin '$Name'. Available plugins: $($modules.BaseName -join ', ')" }
if (Test-Path -LiteralPath (Join-Path $root "crates/itinavis-$Name-plugin/Cargo.toml") -PathType Leaf) {
    # Cargo-backed providers need their complete engine and dependencies.
    # Compiling only the registration source would create a nonfunctional stub.
    & "$PSScriptRoot/Build-Plugins.ps1" -Release @PSBoundParameters
    return
}
if (!$Rustc) { $Rustc = 'rustc' }
if (!$Target) {
    $Target = ((& $Rustc -vV) -match '^host: ') -replace '^host: ', ''
    if ($LASTEXITCODE -or !$Target) { throw 'Unable to identify Rust host' }
}
$extension = if ($Target -match '-windows-') { 'dll' } elseif ($Target -match '-apple-darwin$') { 'dylib' } else { 'so' }
$directory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
. "$PSScriptRoot/PluginNames.ps1"
$nameOnDisk = (Get-ItinavisModuleNames $extension)[$Name]
if (!$nameOnDisk) { throw "Plugin '$Name' is unavailable for $Target." }
$output = Join-Path $directory $nameOnDisk
if (!$PSCmdlet.ShouldProcess($output, "Build native plugin for $Target")) { return }
[IO.Directory]::CreateDirectory($directory) | Out-Null
if ([IO.File]::GetAttributes($directory) -band [IO.FileAttributes]::ReparsePoint) {
    throw "Refusing to install plugins in a linked directory: $directory"
}
# The Windows linker also emits import libraries. Keep them out of the
# installation and replace the old module only after successful linking.
$stage = Join-Path $directory ('.build-' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($stage) | Out-Null
try {
    $artifact = Join-Path $stage $nameOnDisk
    $options = @(
        $source.FullName, '--edition=2024', '--crate-type=cdylib', '-Copt-level=s',
        '-Cpanic=abort', '-Cstrip=symbols', '--crate-name', "itinavis_$($Name.Replace('-', '_'))",
        '--target', $Target, '-o', $artifact
    )
    if ($Linker) { $options += "-Clinker=$Linker" }
    & $Rustc @options
    if ($LASTEXITCODE -or ![IO.File]::Exists($artifact)) { throw "Failed to build plugin '$Name'" }
    [IO.File]::Move($artifact, $output, $true)
    Write-Output $output
} finally {
    # Remove only the direct linker outputs in this unique staging folder.
    if (!([IO.File]::GetAttributes($stage) -band [IO.FileAttributes]::ReparsePoint)) {
        foreach ($file in [IO.Directory]::EnumerateFiles($stage)) { [IO.File]::Delete($file) }
        [IO.Directory]::Delete($stage)
    }
}
